//! Where the statements of a program are, and which breakpoint stops at
//! which.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use nomi_image::{BlockId, FuncId, Homes, Instr, Pos, StmtKind, StrId};

use crate::program::Program;

/// Where one statement starts.
pub(crate) struct Mark {
    pub(crate) func: FuncId,
    /// A block of the function that has the blocks of `func`.
    pub(crate) block: BlockId,
    /// The instruction of the image's block that it starts at, or their
    /// number for the block's end.
    pub(crate) index: u32,
    pub(crate) pos: Pos,
    pub(crate) kind: StmtKind,
    /// No other statement of its function starts before it on its line. A
    /// breakpoint of the line stops only here, so once each time the program
    /// comes over the line.
    pub(crate) starts_line: bool,
}

/// Every statement of a program, by its number.
pub(crate) struct Marks {
    pub(crate) marks: Vec<Mark>,
    /// The number of each function's first.
    firsts: Vec<u32>,
    named: Vec<Named>,
}

/// A function that a breakpoint can name.
pub(crate) struct Named {
    pub(crate) func: FuncId,
    /// The spellings that name it. The first has neither its file's name nor
    /// type arguments.
    names: Vec<String>,
    /// How a stack names it.
    pub(crate) shown: String,
    /// The number of its first statement.
    pub(crate) first: u32,
}

/// A function's name, which is its title for a test: a compiler may number the
/// functions of tests.
fn given_name(program: &Program, func: FuncId) -> &str {
    let test = program.tests().iter().find(|test| test.func == func);
    match test {
        Some(test) => program.str(test.name),
        None => program.func_name(func),
    }
}

/// How a stack names a function.
pub(crate) fn shown_name(program: &Program, func: FuncId) -> String {
    match given_name(program, func) {
        "lambda" => "<lambda>".to_owned(),
        name => name.to_owned(),
    }
}

/// How source code names a function: `Option.map`.
pub(crate) fn source_name(program: &Program, func: FuncId) -> String {
    spellings(program, func).0
}

/// The last part of a file's path.
pub(crate) fn base(file: &str) -> &str {
    file.rsplit(['/', '\\']).next().unwrap_or(file)
}

impl Marks {
    pub(crate) fn of(program: &Program) -> Marks {
        let mut marks: Vec<Mark> = Vec::new();
        let mut firsts = Vec::new();
        let homes = program.image.homes();
        for func in (0..program.image.funcs.len() as u32).map(FuncId) {
            let first = marks.len();
            firsts.push(first as u32);
            let (home, region) = homes.of(func);
            for (block, held) in program.image[home].blocks_of(region) {
                marks.extend(held.stmts.iter().map(|mark| Mark {
                    func,
                    block,
                    index: mark.index,
                    pos: mark.pos,
                    kind: mark.kind,
                    starts_line: false,
                }));
            }
            let mut starts: HashMap<(StrId, i32), i32> = HashMap::new();
            for mark in &marks[first..] {
                let col = starts.entry((mark.pos.file, mark.pos.line));
                let col = col.or_insert(mark.pos.col);
                *col = mark.pos.col.min(*col);
            }
            for mark in &mut marks[first..] {
                mark.starts_line = starts[&(mark.pos.file, mark.pos.line)] == mark.pos.col;
            }
        }
        let mut all = Marks {
            marks,
            firsts,
            named: Vec::new(),
        };
        all.name(program, &homes);
        all
    }

    /// The number of a function's first statement, if it had one.
    pub(crate) fn first(&self, func: FuncId) -> u32 {
        self.firsts.get(func.0 as usize).copied().unwrap_or(0)
    }

    pub(crate) fn get(&self, number: u32) -> Option<&Mark> {
        self.marks.get(number as usize)
    }

    /// The numbers of a function's statements.
    pub(crate) fn of_function(&self, func: FuncId) -> std::ops::Range<usize> {
        let first = self.first(func) as usize;
        let next = self.firsts.get(func.0 as usize + 1);
        first..next.map_or(self.marks.len(), |&next| next as usize)
    }

    /// Lists the functions that a breakpoint can name: those a module
    /// declares, and the `fn`s inside them.
    fn name(&mut self, program: &Program, homes: &Homes) {
        let mut places = HashMap::new();
        let mut walked = HashSet::new();
        for module in &program.image.modules {
            for &func in module.funcs.iter() {
                let mut pending = vec![func];
                while let Some(func) = pending.pop() {
                    self.add(program, &mut places, func, None);
                    if !walked.insert(func) {
                        continue;
                    }
                    let (home, region) = homes.of(func);
                    let blocks = program.image[home].blocks_of(region);
                    let instrs = blocks.flat_map(|(_, b)| b.instrs.iter());
                    let inside: Vec<FuncId> = instrs
                        .filter_map(|instr| match instr {
                            Instr::FuncValue(value) => Some(value.body),
                            _ => None,
                        })
                        .collect();
                    pending.extend(inside.into_iter().rev());
                }
            }
            for imp in module.impls.iter() {
                if let Ok(func) = program.resolve(imp.func) {
                    let method = program.symbol(imp.method).to_string();
                    self.add(program, &mut places, func, Some(method));
                }
            }
        }
    }

    /// Adds a function, or to one that is there the interface's method that
    /// it is.
    fn add(
        &mut self,
        program: &Program,
        places: &mut HashMap<FuncId, usize>,
        func: FuncId,
        method: Option<String>,
    ) {
        if let Some(&at) = places.get(&func) {
            self.named[at].names.extend(method);
            return;
        }
        let body = &program.image[func];
        let name = given_name(program, func);
        let is_written = body.pos.line > 0 && !body.pos.synth;
        if matches!(name, "lambda" | "") || !is_written || self.of_function(func).is_empty() {
            return;
        }
        let (plain, stem, args) = spellings(program, func);
        let mut names = vec![plain.clone(), format!("{stem}.{plain}")];
        if !args.is_empty() {
            names.extend([format!("{plain}{args}"), format!("{stem}.{plain}{args}")]);
        }
        let is_impl = body.sym.is_some_and(|sym| program.image[sym].imp.is_some());
        names.extend(is_impl.then(|| name.to_owned()));
        names.extend(method);
        places.insert(func, self.named.len());
        self.named.push(Named {
            func,
            names,
            shown: shown_name(program, func),
            first: self.first(func),
        });
    }

    /// The functions a name is of. Several instances of a generic function
    /// have one, and several impls of an interface's method.
    pub(crate) fn called(&self, name: &str) -> impl Iterator<Item = &Named> {
        let name = unspaced(name);
        let is_one = move |named: &&Named| named.names.iter().any(|n| unspaced(n) == name);
        self.named.iter().filter(is_one)
    }

    /// The names closest to one that names nothing, the closest first.
    pub(crate) fn similar(&self, name: &str) -> Vec<String> {
        let want = unspaced(name).to_lowercase();
        if want.is_empty() {
            return Vec::new();
        }
        let last = |name: &str| name.rsplit('.').next().unwrap_or_default().to_owned();
        let mut best: HashMap<&str, usize> = HashMap::new();
        for named in &self.named {
            let Some(name) = named.names.first() else {
                continue;
            };
            let lower = name.to_lowercase();
            let mut apart = distance(&want, &lower);
            if !want.contains('.') {
                apart = apart.min(distance(&want, &last(&lower)));
            }
            if last(&lower) == last(&want) || lower.contains(&want) {
                apart = apart.min(1);
            } else if apart > (want.len() / 3).max(2) {
                continue;
            }
            let least = best.entry(name).or_insert(apart);
            *least = apart.min(*least);
        }
        let mut best: Vec<(usize, &str)> = best.into_iter().map(|(n, apart)| (apart, n)).collect();
        best.sort_unstable();
        best.into_iter()
            .take(5)
            .map(|(_, n)| n.to_owned())
            .collect()
    }

    /// The file and the line that a breakpoint of `line` stops at: the first
    /// at or after it where a statement of the same file starts.
    pub(crate) fn landing(&self, program: &Program, file: &str, line: i32) -> Option<(StrId, i32)> {
        let mut same: HashMap<StrId, bool> = HashMap::new();
        let after = self.marks.iter().filter(|mark| mark.pos.line >= line);
        let here = after.filter(|mark| {
            let id = mark.pos.file;
            *same
                .entry(id)
                .or_insert_with(|| same_file(program.str(id), file))
        });
        let places = here.map(|mark| (mark.pos.file, mark.pos.line));
        places.min_by_key(|&(_, line)| line)
    }
}

/// A function's name as source code calls it, its file's name, and its type
/// arguments: `Option.map`, `option` and `<Int, Int>`.
fn spellings(program: &Program, func: FuncId) -> (String, String, String) {
    let body = &program.image[func];
    let file = base(program.str(body.pos.file));
    let stem = file.strip_suffix(".nomi").unwrap_or(file).to_owned();
    let cut = |name: &str| match name.split_once('<') {
        Some((name, args)) => (name.to_owned(), format!("<{args}")),
        None => (name.to_owned(), String::new()),
    };
    let imp = body.sym.and_then(|sym| program.image[sym].imp.as_ref());
    if let Some(imp) = imp {
        let (ty, args) = cut(program.str(imp.ty));
        return (format!("{ty}.{}", &**program.str(imp.func)), stem, args);
    }
    let (name, args) = cut(given_name(program, func));
    let own = name.strip_prefix(&format!("{stem}.")).map(str::to_owned);
    (own.unwrap_or(name), stem, args)
}

fn unspaced(name: &str) -> String {
    name.split_whitespace().collect()
}

/// How many letters to put in, take out or change to make one of the other.
fn distance(a: &str, b: &str) -> usize {
    let mut above: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut row = vec![i + 1];
        for (j, y) in b.bytes().enumerate() {
            let changed = above[j] + usize::from(x != y);
            row.push(changed.min(above[j + 1] + 1).min(row[j] + 1));
        }
        above = row;
    }
    above[b.len()]
}

/// Whether two paths name one file: they are equal, or one is relative and
/// the other ends in it.
pub(crate) fn same_file(a: &str, b: &str) -> bool {
    let (a, b) = (cleaned(a), cleaned(b));
    let (whole, part) = match (a.is_absolute(), b.is_absolute()) {
        (true, false) => (a, b),
        (false, true) => (b, a),
        _ => return a == b,
    };
    whole.ends_with(part)
}

/// A path without its `.` and `..` parts, as far as it names what they leave.
fn cleaned(path: &str) -> PathBuf {
    let mut clean = PathBuf::new();
    for part in Path::new(path).components() {
        let goes_up = part == Component::ParentDir;
        let names = matches!(clean.components().next_back(), Some(Component::Normal(_)));
        match part {
            Component::CurDir => {}
            _ if goes_up && names => {
                clean.pop();
            }
            part => clean.push(part),
        }
    }
    clean
}
