//! Holds what an editor asks at a place (nomi-query) to Go's answers, over
//! every program of the export, those the parser refuses among them.
//!
//! Go's rows are in each program's `editor.jsonl`. An `at` row is a token of
//! a sample: the names that the scopes inside the file's own have there, what
//! the name there stands for, and how the file writes the type of a local. Go
//! puts the names of a lambda's body in the lambda's own scope and the crate in
//! the body's, so the names that are defined later in the text are left out. A
//! `pun` row is what a punned label stands for beside the value. An `error`
//! row is what the language server says of a file with syntax errors, beside
//! those.
//!
//! What a name stands for is compared as `bodies.rs` compares it.
//! `editor.txt` lists the rows that differ, `-` for what Go says and `+` for
//! what the crates do. Those that have a cause that is known are
//! counted by it. `NOMI_CHECK_WRITE=1` writes the list again.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use nomi_check::arena::FileId;
use nomi_check::program::{Label, Means, Program, Target};
use nomi_check::source::Sources;
use nomi_query::{frames_at, label_at, meaning_at, name_at, nodes_at, spell_type, Around};
use nomi_syntax::token::Pos;

use crate::bodies::{agrees, go_omits, Row};
use crate::json::Json;
use crate::programs::{all, each, held, load};
use crate::rows::Writer;

/// How many of Go's rows there are and agree, by what they say, and what
/// differs.
#[derive(Default)]
struct Found {
    counts: BTreeMap<&'static str, (usize, usize)>,
    differ: Vec<String>,
    causes: BTreeMap<&'static str, usize>,
    refused: usize,
}

impl Found {
    /// Compares one part of a row, and answers whether the sides agree.
    fn compare(&mut self, what: &'static str, at: &str, agree: bool, want: &str, have: &str) {
        let count = self.counts.entry(what).or_default();
        count.1 += 1;
        count.0 += usize::from(agree);
        for (sign, said) in [('-', want), ('+', have)] {
            if !agree && !said.is_empty() {
                let said = said.replace('\n', "\\n");
                self.differ.push(format!("{what} {at} {sign} {said}"));
            }
        }
    }

    fn join(&mut self, program: &str, other: Found) {
        for (what, (agree, total)) in other.counts {
            let count = self.counts.entry(what).or_default();
            count.0 += agree;
            count.1 += total;
        }
        let lines = other.differ.iter().map(|x| format!("{program} {x}"));
        self.differ.extend(lines);
        for (cause, n) in other.causes {
            *self.causes.entry(cause).or_default() += n;
        }
        self.refused += other.refused;
    }
}

/// What the names of one file are compared with.
struct Of<'w, 'a> {
    writer: &'w Writer<'a>,
    file: FileId,
    name: String,
    aliases: Vec<String>,
    selves: Vec<String>,
}

impl Of<'_, '_> {
    /// Whether `have` is what Go's symbol `means` names at `at`.
    fn agrees(&self, at: &str, want: &Row, have: &Row) -> bool {
        let own = self.writer.line_of(self.file, at);
        let (aliases, selves) = (&self.aliases, &self.selves);
        agrees(&self.name, aliases, selves, own.as_deref(), want, have)
    }

    /// Why the crate has no meaning at `pos`, where Go has `want`.
    fn unnamed(&self, pos: Pos, want: &Row) -> Option<&'static str> {
        let (program, source) = (self.writer.program, &self.writer.sources[self.file]);
        let Some((_, name)) = name_at(source, pos) else {
            return Some("means - at no name");
        };
        let imported = program.files[self.file].imported.iter();
        let mut lost = imported.filter(|x| x.target == Target::Unresolved);
        let in_import = nodes_at(source, pos)
            .iter()
            .any(|x| x.shape.name().starts_with("Import"));
        let is_lost = lost.any(|x| in_import || program.text(x.name) == name);
        if is_lost {
            return Some("means - for an import that leads nowhere");
        }
        let path = nodes_at(source, pos);
        let first = path.first().map_or("", |x| x.shape.name());
        let ends = [
            "Def",
            "Decl",
            "Block",
            "Conformance",
            "Alias",
            "Binding",
            "Func",
            "Type",
        ];
        if !in_import && !ends.iter().any(|x| first.ends_with(x)) {
            return Some("means - in a statement at file level");
        }
        let last = path.iter().rev().find(|x| x.shape.name().ends_with("Def"));
        let in_rule = last.is_some_and(|x| x.shape.name() == "TypeDef");
        if in_rule && want.means.starts_with("SymbolParam") {
            return Some("means - in the rule of a type that is refused");
        }
        self.is_self(pos, want)
            .then_some("means - for the `self` of an import")
    }

    /// Whether Go's symbol `want` at `pos` is the `self` of an import, which
    /// it gives the file that writes it.
    fn is_self(&self, pos: Pos, want: &Row) -> bool {
        let source = &self.writer.sources[self.file];
        let mut path = nodes_at(source, pos).into_iter();
        want.means.starts_with("SymbolModule self ")
            && path.any(|x| x.shape.name().starts_with("Import"))
    }

    /// Why the field of a record is not Go's. A record's type does not say
    /// where its fields are written, so the crate has each label stand for
    /// itself, and Go has it stand for the field of one of the types it was
    /// compared with.
    fn of_record(&self, at: &str, want: &Row, have: &Row) -> Option<&'static str> {
        let field = |x: &Row| {
            let mut parts = x.means.split(' ');
            let kind = parts.next().filter(|x| *x == "SymbolField")?;
            Some((kind.to_string(), parts.next()?.to_string()))
        };
        let is_field = field(want).is_some() && field(want) == field(have);
        let of_record = is_field && !self.agrees(at, want, have);
        of_record.then_some("means - and + for a label of a record")
    }

    /// The names of the frames around `pos`, each with where it is defined.
    fn frames(&self, pos: Pos) -> BTreeSet<String> {
        let program = self.writer.program;
        let mut out = BTreeMap::new();
        for frame in frames_at(program, self.file, pos) {
            let mut own = Vec::new();
            for &id in frame.names.iter().rev() {
                own.push((program.locals[id].name, program.locals[id].pos));
            }
            for &param in &frame.params {
                let of = &program.types.params[param];
                own.push((of.name, of.pos));
            }
            if let Some(block) = frame.block {
                let names = program.scopes[block].names.iter();
                own.extend(names.map(|(&name, x)| (name, x.pos)));
            }
            for (name, pos) in own {
                out.entry(name).or_insert(pos);
            }
        }
        let place = |pos| self.writer.offset(self.file, pos).unwrap_or(0);
        let out = out.into_iter().filter(|x| x.1 < pos);
        out.map(|(name, pos)| format!("{}@{}", program.text(name), place(pos)))
            .collect()
    }
}

/// Why the crate sees the names `new` at a place in `path` and Go, which has
/// `all` in its scopes there, does not.
fn unseen(path: &[Around<'_>], new: &str, all: &[&str]) -> Option<&'static str> {
    let path: Vec<&str> = path.iter().map(|x| x.shape.name()).collect();
    let new: Vec<&str> = new
        .split(' ')
        .map(|x| x.split('@').next().unwrap_or(x))
        .collect();
    let in_all = |name: &&str| {
        let mut all = all.iter();
        all.any(|x| x.rsplit_once('@').is_some_and(|x| x.0 == *name))
    };
    let declaration = path.iter().rev().find(|x| x.ends_with("Def"));
    if path.contains(&"AttachedTest") {
        Some("names + in a test above a declaration")
    } else if new.iter().all(|x| x.starts_with(char::is_uppercase)) {
        Some("names + for the parameters of a type")
    } else if matches!(declaration, Some(&("TypeDef" | "StructDef"))) {
        Some("names + in a type's rule")
    } else if new.iter().all(in_all) {
        Some("names + for a name that its scope binds again later")
    } else {
        None
    }
}

/// Why Go sees more names than the crate where `before` ends, in `path`. A
/// lambda's scope has the names of its body too, and goes on to its `end`.
fn ended(path: &[Around<'_>], before: &str) -> Option<&'static str> {
    let is_lambda = path.iter().any(|x| x.shape.name() == "Lambda");
    let is_end = is_lambda && before.ends_with("end");
    is_end.then_some("names - after the `end` of a lambda")
}

/// What Go's symbol in the field `name` of a row names.
fn symbol(row: &Json, name: &str, ty: Option<String>) -> Option<Row> {
    let of = row.get(name)?;
    let parts = [of.text("kind"), of.text("name"), of.text("at")];
    Some(Row::named(parts.join(" "), ty))
}

/// The place that is `offset` bytes into a file.
fn place(writer: &Writer<'_>, file: FileId, offset: usize) -> Pos {
    let lines = writer.lines(file);
    let line = lines.partition_point(|&x| x <= offset);
    Pos::new(line as u32, (offset - lines[line - 1]) as u32 + 1)
}

fn compared(
    sources: &Sources,
    program: &Program,
    files: &BTreeMap<FileId, String>,
    rows: &str,
) -> Found {
    let mut writer = Writer::new(sources, program);
    writer.names = files.clone();
    let of = |file: FileId| {
        let aliases = program.files[file].modules.iter();
        Of {
            writer: &writer,
            file,
            name: writer.file_name(file),
            aliases: aliases.map(|x| program.text(x.bound).to_string()).collect(),
            selves: writer.interfaces(file),
        }
    };
    let files: BTreeMap<String, Of> = files
        .keys()
        .map(|&x| (writer.file_name(x), of(x)))
        .collect();
    let mut found = Found::default();
    let mut errors = Vec::new();
    for line in rows.lines() {
        let row = Json::read(line);
        if row.text("row") == "error" {
            let (line, col) = (row.text("line"), row.text("col"));
            errors.push(format!("{line}:{col}: {}", row.text("message")));
            continue;
        }
        let at = row.text("at");
        let (name, offset) = at.rsplit_once(':').unwrap_or((at, ""));
        let offset = offset.split('-').next().unwrap_or_default();
        let (Some(of), Ok(offset)) = (files.get(name), offset.parse::<usize>()) else {
            found.compare("place", at, false, "a file", "");
            continue;
        };
        let pos = place(&writer, of.file, offset);
        if row.text("row") == "pun" {
            let want = symbol(&row, "label", Some(row.text("type").to_string()));
            let want = want.unwrap_or_else(|| Row::named(String::new(), None));
            let have = match label_at(program, sources, of.file, pos) {
                Some(Label::Field(x)) => Some(writer.means(x.means, x.ty)),
                Some(Label::Parameter { name, ty, .. }) => {
                    // Go's symbol of a parameter is where the label is.
                    let here = Means::Field {
                        file: of.file,
                        name,
                        pos,
                    };
                    let mut row = writer.means(here, Some(ty));
                    row.means = row.means.replacen("SymbolField", "SymbolArgHint", 1);
                    Some(row)
                }
                None => None,
            };
            if let Some(cause) = have.as_ref().and_then(|x| of.of_record(at, &want, x)) {
                *found.causes.entry(cause).or_default() += 1;
                continue;
            }
            let agree = have.as_ref().is_some_and(|x| of.agrees(at, &want, x));
            let have = have.map_or(String::new(), |x| x.means);
            found.compare("pun", at, agree, &want.means, &have);
            continue;
        }
        let names = row.items("names").iter();
        let all: Vec<&str> = names.map(|x| x.own_text()).collect();
        let names = all.iter().map(|x| x.to_string());
        let is_later = |x: &String| {
            let at = x.rsplit_once('@').and_then(|x| x.1.parse::<usize>().ok());
            at.is_some_and(|x| x >= offset)
        };
        let names = names.filter(|x| !is_later(x));
        let (want, have) = (names.collect::<BTreeSet<_>>(), of.frames(pos));
        let text = |x: &BTreeSet<String>, y: &BTreeSet<String>| {
            x.difference(y).cloned().collect::<Vec<_>>().join(" ")
        };
        let (gone, new) = (text(&want, &have), text(&have, &want));
        let path = nodes_at(&sources[of.file], pos);
        let cause = match (gone.is_empty(), new.is_empty()) {
            (true, false) => unseen(&path, &new, &all),
            (false, true) => ended(&path, &sources[of.file].text[..offset]),
            _ => None,
        };
        match cause {
            Some(cause) => *found.causes.entry(cause).or_default() += 1,
            None => found.compare("names", at, want == have, &gone, &new),
        }
        let named = meaning_at(program, sources, of.file, pos);
        let have = named.map(|x| writer.means(x.means, x.ty));
        let want = symbol(&row, "means", None);
        let missing = match (&want, &have) {
            (Some(want), None) => of.unnamed(pos, want),
            (Some(want), Some(_)) if of.is_self(pos, want) => {
                Some("means - for the `self` of an import")
            }
            (Some(want), Some(have)) => of.of_record(at, want, have),
            (None, Some(_)) if !row.text("shows").is_empty() => Some("means + for a hint of Go's"),
            (None, Some(have)) => {
                let is_omitted = go_omits(&writer, of.file, &format!("ref {at}"), have);
                is_omitted.then_some("means + for a name that Go omits")
            }
            _ => None,
        };
        if let Some(cause) = missing {
            *found.causes.entry(cause).or_default() += 1;
            continue;
        }
        match (want, have) {
            (Some(want), Some(have)) => {
                let agree = of.agrees(at, &want, &have);
                found.compare("means", at, agree, &want.means, &have.means);
            }
            (Some(want), None) => found.compare("means", at, false, &want.means, ""),
            (None, Some(have)) => found.compare("means", at, false, "", &have.means),
            (None, None) => {}
        }
        if let Some(Means::Local(id)) = named.map(|x| x.means) {
            let ty = named.and_then(|x| x.ty).or(program.locals[id].ty);
            let have = ty.and_then(|ty| spell_type(program, sources, of.file, ty));
            let have = have.unwrap_or_default();
            let want = row.text("written");
            found.compare("written", at, want == have, want, &have);
        }
    }
    let mut left: Vec<String> = Vec::new();
    for of in files.values() {
        if sources[of.file].errors.is_empty() {
            continue;
        }
        found.refused += 1;
        let said = program.diagnostics.iter().filter(|x| x.file == of.file);
        left.extend(said.map(|x| {
            let message = x.problem.message(program);
            format!("{}:{}: {message}", x.pos.line, x.pos.col)
        }));
    }
    for want in errors {
        let at = left.iter().position(|x| *x == want);
        found.compare("error", "", at.is_some(), &want, "");
        if let Some(at) = at {
            left.remove(at);
        }
    }
    for have in left {
        found.compare("error", "", false, "", &have);
    }
    found
}

/// Every row agrees but those `editor.txt` lists.
#[test]
fn places_agree_with_go() {
    let Some(cases) = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from) else {
        println!("skipped: NOMI_CHECK_CASES names no directory of cases");
        return;
    };
    let read = |dir: &Path| fs::read_to_string(dir.join("editor.jsonl")).ok();
    let mut found = Found::default();
    let (std, program) = crate::check();
    for file in std.ids() {
        let name = std[file].module.replace('/', "__");
        let rows = read(&cases.join("std").join(&name)).expect("a module's rows");
        let files = BTreeMap::from([(file, format!("{}.nomi", std[file].module))]);
        found.join(&name, compared(&std, &program, &files, &rows));
    }
    let names = all(&cases);
    let programs = Mutex::new(BTreeMap::new());
    each(&names, |name| {
        let dir = cases.join(name);
        let (Some(rows), Some((sources, files))) = (read(&dir), load(&std, &dir)) else {
            return;
        };
        let program = nomi_check::check_bodies_of(&sources, |x| files.contains_key(&x));
        let of = compared(&sources, &program, &files, &rows);
        let mut programs = programs.lock().expect("no check has failed");
        programs.insert(name.to_string(), of);
    });
    let programs = programs.into_inner().expect("every check is done");
    println!("{} programs", programs.len());
    for (name, of) in programs {
        found.join(&name, of);
    }
    for (what, (agree, total)) in &found.counts {
        println!("{what}: {agree} of {total} agree");
    }
    println!("{} files with syntax errors", found.refused);
    let causes = found.causes.iter().map(|(cause, n)| format!("{n} {cause}"));
    let list: Vec<String> = causes.chain(found.differ).collect();
    held("tests/std/editor.txt", list.iter().map(String::as_str));
}
