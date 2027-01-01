//! Imports.

use super::comments::{add_leading, ListComments};
use super::*;
use crate::lexer::lex;

/// The names between an import's braces.
#[derive(Default)]
struct Names {
    names: Vec<Node>,
    aliases: Vec<Option<Node>>,
    /// Where `self` stands among them.
    parent: Option<Pos>,
}

/// The name a segment of an import's path is.
fn name_of(segment: &Node) -> &str {
    match &segment.kind {
        NodeKind::Ident(x) => &x.name,
        NodeKind::TypeIdent(x) => &x.name,
        _ => "",
    }
}

/// The first name of each import in `text`, a source that may not parse whole,
/// and the import's line.
pub fn imported(text: &str) -> Vec<(u32, String)> {
    let first = |line: u32, import: &ImportStmt| {
        let name = import.module_path.first().map(name_of)?;
        (!name.is_empty()).then(|| (line, name.to_string()))
    };
    let mut out = Vec::new();
    for node in parse_resilient(&lex(text.as_bytes())).nodes {
        match &node.kind {
            NodeKind::ImportStmt(x) => out.extend(first(node.pos().line, x)),
            NodeKind::ImportBlock(x) => {
                let entries = x.entries.iter();
                out.extend(entries.filter_map(|x| first(x.pos().line, &x.kind)));
            }
            _ => {}
        }
    }
    out
}

fn joined(segments: &[Node]) -> String {
    let names: Vec<&str> = segments.iter().map(name_of).collect();
    names.join(paths::SEPARATOR)
}

/// How a path of which the first `file_segments` name the file is written.
fn path_text(path: &[Node], file_segments: usize) -> String {
    let (file, names) = path.split_at(file_segments.min(path.len()));
    let mut out = joined(file);
    for name in names {
        out.push('.');
        out.push_str(name_of(name));
    }
    out
}

fn as_import_block(intro: &str, paths: &[String]) -> String {
    let lines: String = paths.iter().map(|p| format!("\n    {p}")).collect();
    format!("{intro}:\nimport{lines}\nend")
}

/// Rejects a `pub import` that would pass on a file.
fn no_file_re_export(import: &ImportStmt, at: Pos) -> Parsed<()> {
    let is_file = import.file_segments as usize == import.module_path.len();
    let self_is_file = import.include_parent && is_file;
    let binds_file = import.names.is_empty() && !import.include_parent;
    let Some(last) = import.module_path.last() else {
        return Ok(());
    };
    if !binds_file && !self_is_file {
        return Ok(());
    }
    let path = path_text(&import.module_path, import.file_segments as usize);
    let hint = if self_is_file {
        format!("remove `self` to re-export only the listed items, or have importers import `{path}` directly")
    } else {
        format!("list the items to re-export, as in `pub import {path}.{{name, Type}}`, or have importers import `{path}` directly")
    };
    let message = format!(
        "`{}` is a file, and a file cannot be re-exported",
        name_of(last)
    );
    Err(ParseError::new(at, message).hint(hint).into())
}

/// Joins each entry to the one before it when both list names of one path.
fn merge(entries: Vec<Syntax<ImportStmt>>) -> Vec<Syntax<ImportStmt>> {
    let mut out: Vec<Syntax<ImportStmt>> = Vec::new();
    for entry in entries {
        match out.last_mut() {
            Some(before)
                if !entry.kind.include_parent
                    && !before.kind.include_parent
                    && before.kind.module_path.len() == entry.kind.module_path.len()
                    && std::iter::zip(&before.kind.module_path, &entry.kind.module_path)
                        .all(|(a, b)| name_of(a) == name_of(b)) =>
            {
                before.kind.names.extend(entry.kind.names);
                before.kind.aliases.extend(entry.kind.aliases);
            }
            _ => out.push(entry),
        }
    }
    out
}

impl<'t> Parser<'t> {
    /// Reads an import, whose `pub` was `public`.
    pub(super) fn import(&mut self, public: Option<&Token>) -> Parsed<Node> {
        let word = self.next();
        let mut node = if self.at_line_end() || self.at(T::End) {
            self.import_block(word)?
        } else {
            let pos = self.peek().pos;
            let mut entries = self.import_entry(word)?;
            if entries.len() == 1 {
                entries.remove(0).up()
            } else {
                let block = ImportBlock {
                    entries,
                    public: false,
                    end_trivia: Vec::new(),
                };
                self.node(block, pos)
            }
        };
        let Some(public) = public else {
            return Ok(node);
        };
        let export = |import: &mut ImportStmt| {
            import.public = true;
            no_file_re_export(import, public.pos)
        };
        match &mut node.kind {
            NodeKind::ImportStmt(import) => export(import)?,
            NodeKind::ImportBlock(block) => {
                block.public = true;
                for entry in &mut block.entries {
                    export(&mut entry.kind)?;
                }
            }
            _ => {}
        }
        Ok(node)
    }

    fn import_block(&mut self, word: &Token) -> Parsed<Node> {
        let mut entries: Vec<Syntax<ImportStmt>> = Vec::new();
        let end_trivia = loop {
            let leading = self.leading_trivia();
            if self.at_end() || self.at(T::End) {
                break leading;
            }
            let mut read = self.import_entry(word)?;
            if let Some(first) = read.first_mut() {
                add_leading(first, leading);
            }
            if let Some(last) = read.last_mut() {
                if let Some(t) = self.trailing_comment(last.head.pos.line) {
                    last.head.comments_mut().trailing.push(t);
                }
            }
            entries.extend(read);
            if self.at(T::Comma) {
                return fail(self.peek().pos, "import blocks are newline-separated, not comma-separated — put each entry on its own line");
            }
        };
        self.expect_end(word, "the import block")?;
        let block = ImportBlock {
            entries,
            public: false,
            end_trivia,
        };
        Ok(self.node(block, word.pos))
    }

    /// Reads one path and what it imports. A list of selectors after a `:`
    /// makes several entries.
    fn import_entry(&mut self, word: &Token) -> Parsed<Vec<Syntax<ImportStmt>>> {
        let first = self.peek();
        if first.kind == T::Extern {
            return fail(
                first.pos,
                "runtime-provided declarations use `host`, not `extern`",
            );
        }
        if first.kind != T::Path && !paths::is_import_segment(first) {
            if first.kind == T::ColonColon {
                return paths::stray_separator(first);
            }
            return fail(word.pos, "expected import path after 'import'");
        }
        let pos = first.pos;
        let segments: Vec<Node> = if first.kind == T::Path {
            paths::segments(first)
                .into_iter()
                .map(|s| {
                    self.segment(
                        s.name.starts_with(|c: char| c.is_ascii_uppercase()),
                        &s.name,
                        s.pos,
                    )
                })
                .collect()
        } else {
            vec![self.name_node(first)]
        };
        self.pos += 1;
        if self.at(T::ColonColon) {
            if self.peek_at(1).kind == T::LBrace {
                self.pos += 1;
                return self.grouped_path(&segments);
            }
            return paths::stray_separator(self.peek());
        }
        if self.accept(T::Dot) {
            return Ok(vec![self.selector(&segments, pos)?]);
        }
        if self.accept(T::Slash) {
            return self.slash_in_path(&segments);
        }
        if self.accept(T::Colon) {
            let mut entries = Vec::new();
            loop {
                entries.push(self.selector(&segments, pos)?);
                if !self.accept(T::Comma) {
                    return Ok(merge(entries));
                }
            }
        }
        let alias = self.import_alias(pos)?;
        let file_segments = segments.len();
        let mut entry = self.entry(segments, file_segments, Names::default(), pos);
        entry.kind.module_alias = alias.map(Box::new);
        Ok(vec![entry])
    }

    fn entry(
        &mut self,
        module_path: Vec<Node>,
        file_segments: usize,
        names: Names,
        pos: Pos,
    ) -> Syntax<ImportStmt> {
        let entry = ImportStmt {
            module_path,
            file_segments: file_segments as u32,
            names: names.names,
            aliases: names.aliases,
            module_alias: None,
            public: false,
            braced: false,
            include_parent: names.parent.is_some(),
            self_pos: names.parent.unwrap_or_default(),
            path_uses: Vec::new(),
        };
        self.one(entry, pos)
    }

    /// Reads `name`, `Type.name` or `{…}` after the file `segments` name.
    fn selector(&mut self, segments: &[Node], pos: Pos) -> Parsed<Syntax<ImportStmt>> {
        let mut path = segments.to_vec();
        loop {
            if self.accept(T::LBrace) {
                let names = self.import_names(&path_text(&path, segments.len()), pos)?;
                let file_segments = file_segments(&path, segments.len());
                let mut entry = self.entry(path, file_segments, names, pos);
                entry.kind.braced = true;
                return Ok(entry);
            }
            let t = self.peek();
            if !matches!(t.kind, T::TypeIdent | T::Ident) {
                return fail(
                    pos,
                    if path.len() == segments.len() {
                        "expected import name after ':'"
                    } else {
                        "expected import owner or name after '.'"
                    },
                );
            }
            self.pos += 1;
            let name = self.name_node(t);
            if self.accept(T::Dot) {
                path.push(name);
                continue;
            }
            let names = Names {
                names: vec![name],
                aliases: vec![self.import_alias(pos)?],
                parent: None,
            };
            let file_segments = file_segments(&path, segments.len());
            return Ok(self.entry(path, file_segments, names, pos));
        }
    }

    /// Reads the names after a `{`. `prefix` is the path before it.
    fn import_names(&mut self, prefix: &str, pos: Pos) -> Parsed<Names> {
        let open = self.pos - 1;
        let mut out = Names::default();
        let mut list = ListComments::default();
        self.list_after(&mut list);
        loop {
            self.skip_separators();
            self.list_after(&mut list);
            self.skip_separators();
            let t = self.peek();
            if t.kind == T::RBrace {
                if out.names.is_empty() && out.parent.is_none() {
                    return fail(pos, "expected name in import list");
                }
                break;
            }
            if t.kind == T::SelfKw {
                if out.parent.is_some() {
                    return fail(t.pos, "duplicate `self` in import list");
                }
                out.parent = Some(t.pos);
                self.pos += 1;
                if self.at(T::As) {
                    return fail(
                        self.peek().pos,
                        "`self` in an import list is a marker, not a name; it cannot be aliased",
                    );
                }
            } else {
                let mut name = self.dotted_import_name(prefix, open, pos)?;
                let alias = self.import_alias(pos)?;
                list.item(out.names.len(), &mut name);
                out.names.push(name);
                out.aliases.push(alias);
            }
            self.list_after(&mut list);
            if !self.accept(T::Comma) {
                break;
            }
            self.skip_separators();
        }
        self.skip_separators();
        self.list_after(&mut list);
        self.skip_separators();
        list.close(&mut out.names);
        if !self.accept(T::RBrace) {
            return fail(pos, "expected '}' after import list");
        }
        Ok(out)
    }

    /// Reads `name` or `Type.name` in a list, as one name.
    fn dotted_import_name(&mut self, prefix: &str, open: usize, pos: Pos) -> Parsed<Node> {
        self.doubled_comma()?;
        let is_name = |t: &Token| matches!(t.kind, T::TypeIdent | T::Ident);
        let first = self.peek();
        if !is_name(first) {
            return fail(pos, "expected name in import list");
        }
        self.pos += 1;
        let mut last = first;
        let mut text = first.text.to_string();
        while self.accept(T::Dot) {
            last = self.peek();
            if last.kind == T::LBrace {
                return self.nested_list(prefix, open);
            }
            if !is_name(last) {
                return fail(pos, "expected import name after '.'");
            }
            self.pos += 1;
            text.push('.');
            text.push_str(&last.text);
        }
        Ok(self.segment(first.kind == T::TypeIdent, &text, last.pos))
    }

    fn import_alias(&mut self, pos: Pos) -> Parsed<Option<Node>> {
        if !self.accept(T::As) {
            return Ok(None);
        }
        let t = self.peek();
        if !matches!(t.kind, T::TypeIdent | T::Ident) {
            return fail(pos, "expected alias name after 'as'");
        }
        self.pos += 1;
        Ok(Some(self.name_node(t)))
    }

    fn name_node(&mut self, t: &Token) -> Node {
        self.segment(t.kind == T::TypeIdent, &t.text, t.pos)
    }

    fn segment(&mut self, is_type: bool, name: &str, pos: Pos) -> Node {
        let name = name.into();
        if is_type {
            self.node(TypeIdent { name }, pos)
        } else {
            self.node(Ident { name }, pos)
        }
    }

    // Errors.

    /// Rejects `a::{b, c}`, at its `{`.
    fn grouped_path<X>(&self, segments: &[Node]) -> Parsed<X> {
        let prefix = joined(segments) + paths::SEPARATOR;
        let mut paths = self.grouped_paths(self.pos, &prefix);
        if paths.is_empty() {
            paths = vec!["std::io".into(), "std::regex.Regex".into()];
        }
        let message = "braces select names from one file, as in `std::regex.{Regex, Match}`";
        let hint = as_import_block(
            "to import several files, list each in an import block",
            &paths,
        );
        Err(ParseError::new(self.peek().pos, message).hint(hint).into())
    }

    /// Rejects a list inside the list whose `{` is token `open`.
    fn nested_list<X>(&self, prefix: &str, open: usize) -> Parsed<X> {
        let mut paths = self.grouped_paths(open, &format!("{prefix}."));
        for path in &mut paths {
            if path.strip_prefix(prefix) == Some(".self") {
                *path = prefix.to_string();
            }
        }
        if paths.is_empty() {
            paths = vec![
                "nucleotide_count".into(),
                "nucleotide_count.Nucleotide.{A, C, G, T}".into(),
            ];
        }
        let hint = as_import_block("give each entry its own line in an import block", &paths);
        let e = ParseError::new(self.peek().pos, "a selector list cannot hold another list");
        Err(e.hint(hint).into())
    }

    /// The path each entry of the list whose `{` is token `open` would have
    /// alone, or none when the list cannot be read.
    fn grouped_paths(&self, open: usize, prefix: &str) -> Vec<String> {
        let mut paths = Vec::new();
        let mut entry = String::new();
        let mut depth = 0;
        let mut finish = |entry: &mut String| {
            let text = std::mem::take(entry);
            if !text.trim().is_empty() {
                paths.push(format!("{prefix}{}", text.trim()));
            }
        };
        for t in &self.tokens[open.min(self.tokens.len())..] {
            match t.kind {
                T::LBrace => {
                    depth += 1;
                    if depth > 1 {
                        entry.push('{');
                    }
                }
                T::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        finish(&mut entry);
                        return paths;
                    }
                    if entry.ends_with(", ") {
                        entry.truncate(entry.len() - 2);
                    }
                    entry.push('}');
                }
                T::Comma | T::Newline => {
                    if depth == 1 {
                        finish(&mut entry);
                    } else if !(depth > 1 && (entry.ends_with('{') || entry.ends_with(", "))) {
                        entry.push_str(", ");
                    }
                }
                T::As => entry.push_str(" as "),
                T::Dot | T::Path => entry.push_str(&t.text),
                _ if paths::is_import_segment(t) => entry.push_str(&t.text),
                _ => return Vec::new(),
            }
        }
        Vec::new()
    }

    /// Rejects `a/b`, after its `/`.
    fn slash_in_path<X>(&self, segments: &[Node]) -> Parsed<X> {
        let slash = self.previous().map_or(Pos::default(), |t| t.pos);
        let mut text = joined(segments);
        let mut rest = self.tokens[self.pos.min(self.tokens.len())..].iter();
        while let Some(t) = rest.next() {
            if t.kind != T::Path && (!paths::is_import_segment(t) || t.kind == T::DotDot) {
                break;
            }
            text.push_str(paths::SEPARATOR);
            text.push_str(&t.text);
            if rest.next().is_none_or(|t| t.kind != T::Slash) {
                break;
            }
        }
        fail(slash, format!("import paths use `::`: write `{text}`"))
    }
}

/// How many segments of `path` name the file, of which `written` were joined
/// by `::`. A lowercase name after a `.` counts, and so does all before it.
fn file_segments(path: &[Node], written: usize) -> usize {
    let is_type = |segment: &&Node| matches!(segment.kind, NodeKind::TypeIdent(_));
    let types = path[written.min(path.len())..]
        .iter()
        .rev()
        .take_while(is_type);
    path.len() - types.count()
}
