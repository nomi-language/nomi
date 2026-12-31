//! What one test can run, for a command that does not run again a test whose
//! code is that of a run it passed, and for one that runs the tests that reach
//! a function (internal/vm/casereach.go).
//!
//! The result of a test that has no effect and reads no hash is decided by
//! its code. Positions are not in the code, so one that only moved is the
//! same. A program is given a position in one place: an assertion's line, in
//! the failure that a `check` answers, or that an `assert` of a function
//! answers as its `Err`. Those lines are apart from the code, so that a
//! command can tell that nothing but them is new.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use nomi_crypto::sha256;
use nomi_image::*;

use crate::calls::crosses;
use crate::crossings::{crossing, Cost, Kind};
use crate::edge::Edge;
use crate::linked::Linked;
use crate::walk::{entry, Roots, Walk};

/// The tests of an image, of which each is walked alone.
pub struct Cases<'i> {
    linked: Rc<Linked<'i>>,
    /// The whole path of a file that the image names.
    whole: &'i dyn Fn(&str) -> PathBuf,
    /// What was worked out of a function, which tests share.
    code: HashMap<FuncId, Rc<Code>>,
}

/// What one test can run.
pub struct CaseReach<'i> {
    walk: Walk<'i>,
    body: FuncId,
}

/// The code that a test can run, as sums that say whether it is another
/// test's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseCode {
    /// Each function, by its name, with its code.
    pub functions: Vec<u8>,
    /// The lines that the test can be given.
    pub lines: Vec<u8>,
}

struct Code {
    /// The linkage name, or the function's own with its file.
    key: Vec<u8>,
    sum: Vec<u8>,
    /// The lines of each `check`, and of the other assertions.
    checks: Vec<i64>,
    others: Vec<i64>,
}

impl<'i> Cases<'i> {
    /// `whole` answers the whole path of a file that the image names, which is
    /// the same wherever the command runs. It is not asked of a file of std.
    pub fn new(image: &'i Image, whole: &'i dyn Fn(&str) -> PathBuf) -> Cases<'i> {
        Cases {
            linked: Rc::new(Linked::new(image)),
            whole,
            code: HashMap::new(),
        }
    }

    pub fn listed(&self) -> impl Iterator<Item = (&str, &'i TestCase)> {
        let tests = entry(self.linked.image).into_iter();
        let tests = tests.flat_map(|x| x.tests.iter());
        tests.map(|x| (self.linked.str(x.name), x))
    }

    pub fn reach(&self, case: &TestCase) -> CaseReach<'i> {
        let boot = case.group.boot;
        let startup = case.group.startup.filter(|_| boot.is_some());
        let boots: Vec<SymbolId> = boot.into_iter().chain(startup).collect();
        let roots = Roots {
            funcs: &[case.func],
            kind: Edge::Test,
            boots: &boots,
            late: &[],
        };
        CaseReach {
            walk: Walk::of(self.linked.clone(), roots),
            body: case.func,
        }
    }

    pub fn code(&mut self, of: &CaseReach) -> CaseCode {
        // An `assert` that fails in the test itself ends it, and its line is
        // in no value.
        let body = self.linked.makers(of.body);
        let mut parts = Vec::new();
        for &func in of.walk.functions() {
            let code = self.code_of(func);
            let mut lines = code.checks.clone();
            if !body.contains(&func) {
                lines.extend(&code.others);
                lines.sort_unstable();
            }
            parts.push((code, lines));
        }
        parts.sort_by(|(a, x), (b, y)| (&a.key, &a.sum, x).cmp(&(&b.key, &b.sum, y)));
        let (mut functions, mut lines) = (Vec::new(), Vec::new());
        for (code, at) in parts {
            functions.extend(sha256(&code.key));
            functions.extend(&code.sum);
            lines.extend((at.len() as u64).to_le_bytes());
            lines.extend(at.iter().flat_map(|x| x.to_le_bytes()));
        }
        CaseCode {
            functions: sha256(&functions),
            lines: sha256(&lines),
        }
    }

    fn code_of(&mut self, func: FuncId) -> Rc<Code> {
        if let Some(code) = self.code.get(&func) {
            return code.clone();
        }
        let image = self.linked.image;
        let of = &image[func];
        let link = of.sym.map_or(&b""[..], |x| &image[image[x].link]);
        let key = match link {
            b"" => {
                let file = self.file(func);
                let file = file.as_os_str().as_encoded_bytes();
                [b"\0", &image[of.name], b" in ", file].concat()
            }
            link => link.to_vec(),
        };
        let mut code = Code {
            key,
            sum: sha256(&code_of(image, func)),
            checks: Vec::new(),
            others: Vec::new(),
        };
        for instr in self.linked.instrs(func) {
            match instr {
                Instr::Assert(x) if x.kw == AssertKeyword::Check => {
                    code.checks.push(x.pos.line.into());
                }
                Instr::Assert(x) => code.others.push(x.pos.line.into()),
                Instr::Subtests(x) => {
                    code.others.push(x.pos.line.into());
                    if x.name != Temp::NONE {
                        code.others.push(x.name_line.into());
                    }
                }
                _ => {}
            }
        }
        let code = Rc::new(code);
        self.code.insert(func, code.clone());
        code
    }

    /// Where the file that declares `func` is. A file of std has a path from
    /// std's directory.
    fn file(&self, func: FuncId) -> PathBuf {
        let name = self.linked.file(func);
        match self.linked.is_std(func) {
            true => name.into(),
            false => (self.whole)(name),
        }
    }

    /// The functions that `line` of the file at `path` is in: of those whose
    /// code spans the line, the ones declared last, so that a function within
    /// another answers for its own lines. Each instance of a generic function
    /// is one of them.
    pub fn functions_at(&self, path: &Path, line: i64) -> Vec<FuncId> {
        let image = self.linked.image;
        let (mut out, mut best) = (Vec::new(), 0);
        let mut files: HashMap<StrId, bool> = HashMap::new();
        for &func in image.modules.iter().flat_map(|x| x.funcs.iter()) {
            let Pos {
                file, line: start, ..
            } = image[func].pos;
            // A whole path ends with itself alone.
            let is_file = || path.ends_with(self.file(func));
            if i64::from(start) > line
                || start < best
                || !*files.entry(file).or_insert_with(is_file)
                || i64::from(self.last_line(func)) < line
            {
                continue;
            }
            if start > best {
                best = start;
                out.clear();
            }
            out.push(func);
        }
        out
    }

    /// The last line of its file that the code of `func` and of the lambdas it
    /// makes reaches.
    fn last_line(&self, func: FuncId) -> i32 {
        let at = self.linked.image[func].pos;
        let all = self.linked.makers(func).into_iter();
        let instrs = all.flat_map(|x| {
            let own = self.linked.image[x].pos.line;
            let lines = self.linked.instrs(x).map(Instr::pos);
            let lines = lines.filter(|x| x.file == at.file).map(|x| x.end_line);
            lines.chain([own])
        });
        instrs.max().unwrap_or(at.line)
    }
}

impl<'i> Linked<'i> {
    /// `func` and every function that it makes a value of, at any depth.
    fn makers(&self, func: FuncId) -> HashSet<FuncId> {
        let mut out = HashSet::from([func]);
        let mut queue = vec![func];
        while let Some(func) = queue.pop() {
            for instr in self.instrs(func) {
                if let Instr::FuncValue(x) = instr {
                    if out.insert(x.body) {
                        queue.push(x.body);
                    }
                }
            }
        }
        out
    }
}

impl CaseReach<'_> {
    /// Whether the image has a body of everything the test can call.
    pub fn is_whole(&self) -> bool {
        self.walk.missing.is_empty()
    }

    /// [`Walk::lacks`], from the test.
    pub fn lacks(&self) -> impl Iterator<Item = (SymbolId, Option<String>)> + '_ {
        self.walk.lacks()
    }

    /// The key of the host function of each call to one that the test can
    /// make.
    pub fn hosts(&self) -> impl Iterator<Item = &str> {
        let linked = &self.walk.linked;
        let instrs = self.walk.functions().iter().flat_map(|&x| linked.instrs(x));
        let calls = instrs.filter_map(crosses);
        calls.map(|x| x.callee.map_or("", |x| linked.symbol(x)))
    }

    /// Whether the test's code alone decides its result: it has no effect, and
    /// it reads no hash, which has another key in another run.
    pub fn is_pure(&self) -> bool {
        self.hosts().all(|key| {
            crossing(key).is_some_and(|x| x.kind == Kind::Pure && x.cost != Cost::Seeded)
        })
    }

    pub fn reaches(&self, funcs: &[FuncId]) -> bool {
        funcs.iter().any(|&x| self.walk.reached(x))
    }
}
