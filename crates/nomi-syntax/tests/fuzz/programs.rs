//! Writes programs that the checker takes, most of them, with values of many
//! types reaching each other through functions, lambdas, patterns and pipes.
//!
//! A program is made from the templates of [`tables`]. An expression is made
//! for a type: a template is chosen among those of the type, and its holes are
//! expressions in turn, for as many levels as asked. A hole is between `«` and
//! `»`:
//!
//! ```text
//! «List<T>»     an expression of a type
//! «@T»  «|T»    the same, in parentheses, or as what starts a pipe
//! «:T»          the type itself
//! «fn Fn<U, T>» a function, where its type is known from what takes it
//! «y%: U => T»  an expression of the type T that uses y%, a U
//! «x»           the value that a template of `USES` is about
//! «n»  «n+1»    a number below 5, the same in all of a template
//! «m»           another each time
//! «?T»          the `?` that ends the name of a function to `Bool`
//! «~a~b»        one of these, which have holes too
//! ```
//!
//! The types `T`, `U` and `W` of a template are any, `D` one with `Display` and
//! `E` one with `Equatable`. A name that ends in `%` is the program's only one.

use super::random::Random;
use super::Input;

mod tables;

/// How many levels the expression of a binding has.
const DEPTH: usize = 3;

#[derive(Clone, Debug, PartialEq)]
struct Type {
    name: String,
    args: Vec<Type>,
}

impl Type {
    /// Reads `List<(T)>`, with tuples as `Tuple<A, B>` and functions as
    /// `Fn<A, B>`.
    fn read(text: &str) -> Type {
        let mut rest = text;
        let ty = Type::next(&mut rest);
        assert!(rest.is_empty(), "a type of a template: {text}");
        ty
    }

    fn next(rest: &mut &str) -> Type {
        let is_name = |c: char| c.is_ascii_alphanumeric();
        let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
        let mut ty = Type {
            name: rest[..end].to_string(),
            args: Vec::new(),
        };
        *rest = &rest[end..];
        while let Some(after) = rest.strip_prefix(if ty.args.is_empty() { "<" } else { ", " }) {
            *rest = after;
            ty.args.push(Type::next(rest));
        }
        if !ty.args.is_empty() {
            *rest = rest.strip_prefix('>').expect("a type of a template ends");
        }
        ty
    }

    fn is_variable(&self) -> bool {
        self.name.len() == 1
    }

    fn all(&self, is: &dyn Fn(&str) -> bool) -> bool {
        is(&self.name) && self.args.iter().all(|x| x.all(is))
    }

    fn has_display(&self) -> bool {
        self.all(&|x| matches!(x, "Int" | "String" | "Bool" | "Float" | "Box"))
    }

    fn has_equatable(&self) -> bool {
        self.all(&|x| !matches!(x, "Fn" | "Meters" | "Shape"))
    }
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match (&*self.name, &self.args[..]) {
            ("Tuple", [x, y]) => write!(f, "({x}, {y})"),
            ("Fn", [x, y]) => write!(f, "({x}) -> {y}"),
            ("Result", [x]) => write!(f, "Result<{x}, String>"),
            (name, [x]) => write!(f, "{name}<{x}>"),
            (name, _) => f.write_str(name),
        }
    }
}

/// What the variables of a template stand for.
type Bound = Vec<(String, Type)>;

/// Whether `ty` is a `pattern`, whose variables `bound` then has.
fn matches(pattern: &Type, ty: &Type, bound: &mut Bound) -> bool {
    if !pattern.is_variable() {
        return pattern.name == ty.name
            && pattern.args.len() == ty.args.len()
            && pattern
                .args
                .iter()
                .zip(&ty.args)
                .all(|(x, y)| matches(x, y, bound));
    }
    if let Some((_, old)) = bound.iter().find(|x| x.0 == pattern.name) {
        return old == ty;
    }
    bound.push((pattern.name.clone(), ty.clone()));
    match &*pattern.name {
        "D" => ty.has_display(),
        "E" => ty.has_equatable(),
        _ => true,
    }
}

/// The names that an expression can use.
type Scope = Vec<(String, Type)>;

struct Writer {
    random: Random,
    /// How many templates are filled in, which tells their names apart.
    filled: usize,
}

/// One template that is filled in.
struct Filling<'s> {
    bound: Bound,
    scope: &'s Scope,
    /// The levels below this one.
    depth: usize,
    /// The value that it is about.
    given: &'s str,
    n: usize,
}

impl Writer {
    fn ty(&mut self, depth: usize) -> Type {
        const PLAIN: &[&str] = &[
            "Int", "Int", "String", "String", "Bool", "Float", "Meters", "Shape",
        ];
        const OF_ONE: &[&str] = &["List", "Option", "Result", "Box", "Opt"];
        const OF_TWO: &[&str] = &["Tuple", "Fn"];
        let (names, count) = match self.random.below(16) {
            _ if depth == 0 => (PLAIN, 0),
            0..7 => (PLAIN, 0),
            7..13 => (OF_ONE, 1),
            _ => (OF_TWO, 2),
        };
        Type {
            name: self.random.pick(names).to_string(),
            args: (0..count).map(|_| self.ty(depth - 1)).collect(),
        }
    }

    /// The type of `pattern` with what `bound` has for its variables. One that
    /// has nothing gets a type here.
    fn bound(&mut self, pattern: &Type, bound: &mut Bound) -> Type {
        if !pattern.is_variable() {
            let args = pattern.args.iter().map(|x| self.bound(x, bound)).collect();
            return Type {
                name: pattern.name.clone(),
                args,
            };
        }
        if let Some((_, ty)) = bound.iter().find(|x| x.0 == pattern.name) {
            return ty.clone();
        }
        let ty = match &*pattern.name {
            "D" => Type::read(
                self.random
                    .pick::<&str>(&["Int", "String", "Bool", "Float", "Box<Int>"]),
            ),
            "E" => Type::read(self.random.pick::<&str>(&[
                "Int",
                "String",
                "List<Int>",
                "Option<Bool>",
                "Tuple<Int, String>",
                "Opt<Int>",
            ])),
            _ => self.ty(1),
        };
        bound.push((pattern.name.clone(), ty.clone()));
        ty
    }

    /// An expression of the type `ty`.
    fn expr(&mut self, ty: &Type, depth: usize, scope: &Scope) -> String {
        let is_leaf = depth == 0 || self.random.chance(0.15);
        if is_leaf && self.random.chance(0.6) {
            let same: Vec<_> = scope.iter().filter(|x| x.1 == *ty).collect();
            if !same.is_empty() {
                return self.random.pick(&same).0.clone();
            }
        }
        let table = if is_leaf {
            tables::LEAVES
        } else {
            tables::FORMS
        };
        let of_ty = |(pattern, template): &(&str, &'static str)| {
            let mut bound = Bound::new();
            let is_one = matches(&Type::read(pattern), ty, &mut bound);
            is_one.then_some((*template, bound))
        };
        let forms: Vec<_> = table.iter().filter_map(of_ty).collect();
        let (template, bound) = self.random.pick(&forms).clone();
        self.fill(template, bound, if is_leaf { 1 } else { depth }, scope, "")
    }

    /// An expression of the type `ty` that uses `name`, which is a `given`.
    fn using(
        &mut self,
        name: &str,
        given: &Type,
        ty: &Type,
        depth: usize,
        scope: &Scope,
    ) -> String {
        let of_both = |(of, to, template): &(&str, &str, &'static str)| {
            let mut bound = Bound::new();
            let is_one = matches(&Type::read(of), given, &mut bound)
                && matches(&Type::read(to), ty, &mut bound);
            is_one.then_some((*template, bound))
        };
        let uses: Vec<_> = tables::USES.iter().filter_map(of_both).collect();
        let (template, bound) = self.random.pick(&uses).clone();
        self.fill(template, bound, depth, scope, name)
    }

    fn fill(
        &mut self,
        template: &str,
        bound: Bound,
        depth: usize,
        scope: &Scope,
        given: &str,
    ) -> String {
        self.filled += 1;
        let named = template.replace('%', &self.filled.to_string());
        let mut filling = Filling {
            bound,
            scope,
            depth: depth.saturating_sub(1),
            given,
            n: self.random.below(5),
        };
        self.holes(&named, &mut filling)
    }

    fn holes(&mut self, template: &str, filling: &mut Filling) -> String {
        let mut out = String::new();
        let mut rest = template;
        while let Some(at) = rest.find('«') {
            out += &rest[..at];
            rest = &rest[at..];
            let mut depth = 0;
            let end = rest.char_indices().find(|(_, c)| {
                depth += i32::from(*c == '«') - i32::from(*c == '»');
                depth == 0
            });
            let (end, _) = end.expect("a hole of a template ends");
            out += &self.hole(&rest['«'.len_utf8()..end], filling);
            rest = &rest[end + '»'.len_utf8()..];
        }
        out + rest
    }

    fn hole(&mut self, hole: &str, filling: &mut Filling) -> String {
        if let Some(choices) = hole.strip_prefix('~') {
            let choices = choices_of(choices);
            let chosen = self.random.pick(&choices).to_string();
            return self.holes(&chosen, filling);
        }
        if let Some((name, types)) = hole.split_once(": ") {
            let (given, ty) = types.split_once(" => ").expect("a hole that uses a name");
            let given = self.bound(&Type::read(given), &mut filling.bound);
            let ty = self.bound(&Type::read(ty), &mut filling.bound);
            let mut scope = filling.scope.clone();
            scope.push((name.to_string(), given.clone()));
            return self.using(name, &given, &ty, filling.depth, &scope);
        }
        match hole {
            "x" => return filling.given.to_string(),
            "n" => return filling.n.to_string(),
            "m" => return self.random.below(10).to_string(),
            _ => {}
        }
        if let Some(more) = hole.strip_prefix("n+") {
            let more: usize = more.parse().expect("a number");
            return (filling.n + more).to_string();
        }
        let of = |hole: &str| Type::read(hole);
        let (depth, scope) = (filling.depth, filling.scope);
        if let Some(hole) = hole.strip_prefix(':') {
            return self.bound(&of(hole), &mut filling.bound).to_string();
        }
        if let Some(hole) = hole.strip_prefix("fn ") {
            let ty = self.bound(&of(hole), &mut filling.bound);
            let mut bound = Bound::new();
            matches(&of("Fn<U, T>"), &ty, &mut bound);
            return match self.random.below(3) {
                0 => self.expr(&ty, depth, scope),
                _ => self.fill("fn y% -> «y%: U => T»", bound, depth, scope, ""),
            };
        }
        if let Some(hole) = hole.strip_prefix('?') {
            let ty = self.bound(&of(hole), &mut filling.bound);
            return if ty.name == "Bool" { "?" } else { "" }.to_string();
        }
        let mark = hole.chars().next().filter(|x| "@|".contains(*x));
        let ty = self.bound(&of(hole.trim_start_matches(['@', '|'])), &mut filling.bound);
        let expr = self.expr(&ty, depth, scope);
        let is_term = |c: char| c.is_ascii_alphanumeric() || "_.\"".contains(c);
        let is_bare = match mark {
            Some('@') => expr.chars().all(is_term),
            Some(_) => !expr.starts_with("fn "),
            None => true,
        };
        match is_bare {
            true => expr,
            false => format!("({expr})"),
        }
    }
}

/// The parts of `text` between the `~`s that are in no hole of it.
fn choices_of(text: &str) -> Vec<&str> {
    let mut depth = 0;
    let is_between = |c: char| {
        depth += i32::from(c == '«') - i32::from(c == '»');
        c == '~' && depth == 0
    };
    text.split(is_between).collect()
}

/// Whether `text` has the word `name`.
fn has_word(text: &str, name: &str) -> bool {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '?';
    text.split(|c| !is_part(c)).any(|x| x == name)
}

/// The program of the number `n`: a `main` or a test that binds some values,
/// shows each of them, and does some of the things of [`tables::BLOCKS`].
pub fn program(n: u64) -> Input {
    let mut writer = Writer {
        random: Random::new(n),
        filled: 0,
    };
    let is_test = writer.random.chance(0.3);
    // The types and the functions are declared in the body.
    let is_local = writer.random.chance(0.3);
    let mut scope = Scope::new();
    let mut body = String::new();
    let mut declared = String::new();
    for i in 1..2 + writer.random.below(3) {
        let ty = writer.ty(2);
        let value = writer.expr(&ty, DEPTH, &scope);
        let annotation = match writer.random.chance(0.4) {
            true => format!(": {ty}"),
            false => String::new(),
        };
        body += &format!("v{i}{annotation} = {value}\nio.inspect(v{i})\n");
        scope.push((format!("v{i}"), ty));
        for _ in 0..writer.random.below(4) {
            let mut block = *writer.random.pick(tables::BLOCKS);
            if let Some(text) = block.strip_prefix("test\n") {
                // An `assert` is of a test.
                block = if is_test { text } else { "_ = «Int»\n" };
            }
            let block = writer.fill(block, Bound::new(), 2, &scope, "");
            // What goes above the program, and what goes in it.
            match block.split_once("----\n") {
                Some(_) if is_local => {}
                Some((above, block)) => {
                    declared += &format!("{above}\n");
                    body += &format!("begin\n{block}end\n");
                }
                None => body += &format!("begin\n{block}end\n"),
            }
        }
    }
    if is_test {
        body += "assert Iter.count([v1]) == 1\n";
    }
    if writer.random.chance(0.25) {
        body = body.replace("io.inspect(", "peek(");
    }
    let mut text = format!("{}\n", tables::GENERIC_TYPES);
    let mut functions = String::new();
    // Two that call each other are not declared in a body.
    let mut both = String::new();
    for function in tables::FUNCTIONS.split("\n\n") {
        let name = function["fn ".len()..]
            .split('<')
            .next()
            .unwrap_or_default();
        // One that calls another comes before it in the table, and after it in
        // a body, where a name is seen by what follows it.
        if !is_local || has_word(&body, name) || has_word(&functions, name) {
            let of = match has_word(function, "evens") {
                true => &mut both,
                false => &mut functions,
            };
            *of = format!("{}\n\n{of}", function.trim_end());
        }
    }
    let head = if is_test {
        "test \"generated\""
    } else {
        "fn main()"
    };
    let types = tables::PLAIN_TYPES;
    text += &match is_local {
        true => format!("{both}{head}\n{types}\n{functions}{body}end\n"),
        false => format!("{types}\n{both}{functions}{declared}{head}\n{body}end\n"),
    };
    let mut imports = String::new();
    for (word, import) in tables::IMPORTS {
        if has_word(&text, word) {
            imports += &format!("import {import}\n");
        }
    }
    Input {
        name: format!("program {n}"),
        text: format!("{imports}\n{text}").into_bytes(),
    }
}
