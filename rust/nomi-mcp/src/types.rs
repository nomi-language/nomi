//! Types as a search compares them: by their text, with no name looked up.
//!
//! A single capital letter stands for any type. [`Search::score`] says whether
//! a function takes and answers what a query asks, and how near it is.

use std::collections::HashMap;

/// A name with its arguments, `Map<K, V>`. A tuple has the name `#`, and a
/// function `->` with its result last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Type {
    pub name: String,
    pub args: Vec<Type>,
}

impl Type {
    pub fn named(name: impl Into<String>) -> Type {
        let (name, args) = (name.into(), Vec::new());
        Type { name, args }
    }

    pub fn parse(text: &str) -> Type {
        let text = text.trim();
        if text.starts_with('(') {
            if let Some(arrow) = arrow(text) {
                let mut args = list(inside(text[..arrow].trim()));
                args.push(Type::parse(&text[arrow + 2..]));
                let name = "->".to_string();
                return Type { name, args };
            }
            let inner = inside(text);
            let parts = split(inner);
            if parts.len() >= 2 {
                let args = parts.into_iter().map(Type::parse).collect();
                let name = "#".to_string();
                return Type { name, args };
            }
            // A parenthesis that nothing closes is part of a name.
            if inner.len() < text.len() {
                return Type::parse(inner);
            }
        }
        let args = text.find('<').filter(|x| *x > 0 && text.ends_with('>'));
        match args {
            Some(at) => Type {
                name: text[..at].to_string(),
                args: list(&text[at + 1..text.len() - 1]),
            },
            None => Type::named(text),
        }
    }

    fn is_variable(&self) -> bool {
        self.args.is_empty() && matches!(self.name.as_bytes(), [b'A'..=b'Z'])
    }

    /// The type with each variable that `given` has as what it is there.
    fn with(&self, given: &Bindings) -> Type {
        if let Some(own) = given.get(&self.name).filter(|_| self.is_variable()) {
            return own.clone();
        }
        Type {
            name: self.name.clone(),
            args: self.args.iter().map(|x| x.with(given)).collect(),
        }
    }

    /// Whether `of` is this type for some types in the places of its
    /// variables, which `given` gets.
    fn matches(&self, of: &Type, given: &mut Bindings) -> bool {
        if self.is_variable() {
            let own = given.entry(self.name.clone());
            return own.or_insert_with(|| of.clone()) == of;
        }
        let mut args = self.args.iter().zip(&of.args);
        self.name == of.name
            && self.args.len() == of.args.len()
            && args.all(|x| x.0.matches(x.1, given))
    }
}

type Bindings = HashMap<String, Type>;

fn list(text: &str) -> Vec<Type> {
    split(text).into_iter().map(Type::parse).collect()
}

/// Each byte of `text` that is in no brackets, with its place.
fn outside(text: &str) -> impl Iterator<Item = (usize, u8)> + '_ {
    let (mut depth, mut before) = (0, 0);
    text.bytes().enumerate().filter(move |&(_, byte)| {
        let is_arrow = byte == b'>' && before == b'-';
        before = byte;
        match byte {
            b'<' | b'(' | b'[' | b'{' => depth += 1,
            b'>' | b')' | b']' | b'}' if !is_arrow => depth -= 1,
            _ => return depth == 0,
        }
        false
    })
}

/// The parts of `text` between the commas that are in no brackets.
fn split(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, _) in outside(text).filter(|x| x.1 == b',') {
        out.push(text[start..at].trim());
        start = at + 1;
    }
    let rest = text[start..].trim();
    out.extend((!rest.is_empty()).then_some(rest));
    out
}

/// Where the first `->` in no brackets is.
fn arrow(text: &str) -> Option<usize> {
    let mut dashes = outside(text).filter(|x| x.1 == b'-');
    dashes.find(|x| text[x.0..].starts_with("->")).map(|x| x.0)
}

/// `text` without the parentheses around the whole of it.
fn inside(text: &str) -> &str {
    let inner = text.strip_prefix('(').and_then(|x| x.strip_suffix(')'));
    inner.unwrap_or(text)
}

/// What a function takes and answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    pub takes: Vec<Taken>,
    pub answers: Type,
    /// The interfaces that a type for each variable has.
    pub bounds: HashMap<String, Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub ty: Type,
    /// Whether a call may leave it out.
    pub has_default: bool,
}

/// One type that stands for another: a type with an impl and the interface, or
/// a subtype and its parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub from: Type,
    pub to: Type,
}

/// The steps from each type, by its name.
#[derive(Debug, Default)]
pub struct Steps {
    pub impls: HashMap<String, Vec<Step>>,
    pub parents: HashMap<String, Vec<Step>>,
}

impl Steps {
    fn parents(&self, of: &Type) -> Vec<Type> {
        let steps = self.parents.get(&of.name).into_iter().flatten();
        let parents = steps.filter_map(|x| {
            let mut given = Bindings::new();
            let is_it = x.from.matches(of, &mut given);
            is_it.then(|| x.to.with(&given))
        });
        parents.collect()
    }

    /// Whether `of`, or a type that it is a subtype of, implements the
    /// interface with this name.
    fn implements(&self, of: &Type, interface: &str) -> bool {
        let mut own = self.impls.get(&of.name).into_iter().flatten();
        own.any(|x| x.to.name == interface)
            || self
                .parents(of)
                .iter()
                .any(|x| self.implements(x, interface))
    }
}

/// The most parameters that a query has. Each order of them is tried.
const MOST: usize = 5;

/// What a query asks for: a function that takes these types, in any order,
/// and answers this one.
#[derive(Debug, PartialEq, Eq)]
pub struct Search {
    takes: Vec<Type>,
    answers: Type,
}

impl Search {
    /// None when `query` has no `->`.
    pub fn parse(query: &str) -> Option<Search> {
        let query = query.trim();
        let arrow = query.rfind("->")?;
        let mut before = outside(query).take_while(|x| x.0 <= arrow);
        before.find(|x| x.0 == arrow)?;
        Some(Search {
            takes: list(inside(query[..arrow].trim())),
            answers: Type::parse(&query[arrow + 2..]),
        })
    }

    /// 0 for a function with these types but for the names of the variables, 1
    /// for one that has a variable in the place of a type, and 2 for one where
    /// an impl or a subtype's parent makes them fit. None when it is no answer.
    pub fn score(&self, of: &Signature, steps: &Steps) -> Option<u8> {
        let needs = of.takes.iter().filter(|x| !x.has_default).count();
        if self.takes.len() > MOST || !(needs..=of.takes.len()).contains(&self.takes.len()) {
            return None;
        }
        let fit = Fit {
            of,
            steps,
            names: HashMap::new(),
            types: Bindings::new(),
            is_instance: false,
            is_stepped: false,
        };
        self.best(fit, &mut vec![false; of.takes.len()], 0)
    }

    /// The best score with the parameters from `next` on each in a place that
    /// `used` has not.
    fn best(&self, fit: Fit, used: &mut [bool], next: usize) -> Option<u8> {
        let Some(ty) = self.takes.get(next) else {
            let mut takes = fit.of.takes.iter().zip(&*used);
            let is_whole = takes.all(|x| *x.1 || x.0.has_default);
            let mut fit = fit;
            let answers = &fit.of.answers;
            return (is_whole && fit.fits(&self.answers, answers, Way::Out)).then(|| fit.score());
        };
        let mut best = None;
        for place in 0..used.len() {
            let mut fit = fit.clone();
            if used[place] || !fit.fits(ty, &fit.of.takes[place].ty, Way::In) {
                continue;
            }
            used[place] = true;
            let score = self.best(fit, used, next + 1);
            used[place] = false;
            best = best.min(score).or(best).or(score);
            if best == Some(0) {
                break;
            }
        }
        best
    }
}

/// Which way a value goes between the query's type and the function's. Only the
/// type that it has may be a subtype of the other.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// To a parameter of the function.
    In,
    /// From the function, as its result.
    Out,
}

/// How the types of a query fit a function's, so far.
#[derive(Clone)]
struct Fit<'a> {
    of: &'a Signature,
    steps: &'a Steps,
    /// The function's variable that each of the query's is.
    names: HashMap<String, String>,
    /// What each of the function's variables is.
    types: Bindings,
    is_instance: bool,
    is_stepped: bool,
}

impl Fit<'_> {
    fn score(&self) -> u8 {
        match (self.is_stepped, self.is_instance) {
            (true, _) => 2,
            (false, true) => 1,
            (false, false) => 0,
        }
    }

    /// Does what `attempt` does when that answers true, and else nothing.
    fn or_undo(&mut self, attempt: impl FnOnce(&mut Self) -> bool) -> bool {
        let before = self.clone();
        let is_done = attempt(self);
        if !is_done {
            *self = before;
        }
        is_done
    }

    /// Whether the query's type `asked` stands for the function's `own`, for a
    /// value that goes this `way`.
    fn fits(&mut self, asked: &Type, own: &Type, way: Way) -> bool {
        if own.is_variable() {
            return self.binds(asked, own);
        }
        if asked.is_variable() {
            return false;
        }
        if asked.name == own.name && asked.args.len() == own.args.len() {
            let mut args = asked.args.iter().zip(&own.args);
            return args.all(|x| self.fits(x.0, x.1, way));
        }
        // What answers an interface is found for a type that has it too, such as
        // an `Iter` for a list.
        if self.through_impl(asked, own, |fit, up| fit.fits(up, own, way)) {
            return true;
        }
        let parents = match way {
            Way::In => self.steps.parents(asked),
            Way::Out if self.through_impl(own, asked, |fit, up| fit.fits(asked, up, way)) => {
                return true;
            }
            Way::Out => self.steps.parents(own),
        };
        let is_done = parents.iter().any(|parent| {
            self.or_undo(|fit| match way {
                Way::In => fit.fits(parent, own, way),
                Way::Out => fit.fits(asked, parent, way),
            })
        });
        self.is_stepped |= is_done;
        is_done
    }

    fn binds(&mut self, asked: &Type, variable: &Type) -> bool {
        if let Some(bound) = self.types.get(&variable.name) {
            return bound == asked;
        }
        if asked.is_variable() {
            let own = self.names.entry(asked.name.clone());
            if own.or_insert_with(|| variable.name.clone()) != &variable.name {
                return false;
            }
        } else {
            for interface in self.of.bounds.get(&variable.name).into_iter().flatten() {
                if asked.name != *interface && !self.steps.implements(asked, interface) {
                    return false;
                }
                self.is_stepped = true;
            }
            self.is_instance = true;
        }
        self.types.insert(variable.name.clone(), asked.clone());
        true
    }

    /// Whether `of` implements the interface `to`, by an impl whose interface
    /// `fits`.
    fn through_impl(
        &mut self,
        of: &Type,
        to: &Type,
        fits: impl Fn(&mut Self, &Type) -> bool,
    ) -> bool {
        let steps = self.steps.impls.get(&of.name).into_iter().flatten();
        let is_done = steps.filter(|x| x.to.name == to.name).any(|step| {
            let mut given = Bindings::new();
            let is_it = step.from.matches(of, &mut given);
            is_it && self.or_undo(|fit| fits(fit, &step.to.with(&given)))
        });
        self.is_stepped |= is_done;
        is_done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(of: &Type) -> String {
        let args: Vec<String> = of.args.iter().map(text).collect();
        match args.is_empty() {
            true => of.name.clone(),
            false => format!("{}[{}]", of.name, args.join(" ")),
        }
    }

    #[test]
    fn types_as_written() {
        for (written, want) in [
            ("Int", "Int"),
            (" Map<K, List<V>> ", "Map[K List[V]]"),
            ("(A, B)", "#[A B]"),
            ("(A)", "A"),
            ("(A, B) -> C", "->[A B C]"),
            ("((A) -> B, C) -> D", "->[->[A B] C D]"),
            ("List<(A) -> B>", "List[->[A B]]"),
            ("()", ""),
            // What is no type is read to its end too.
            ("(B", "(B"),
            ("((", "(("),
            ("(A, B", "(A, B"),
            ("<", "<"),
            ("Map<", "Map<"),
        ] {
            assert_eq!(text(&Type::parse(written)), want, "{written}");
        }
    }

    fn of(takes: &[&str], answers: &str) -> Signature {
        let taken = |x: &&str| Taken {
            ty: Type::parse(x.trim_end_matches('?')),
            has_default: x.ends_with('?'),
        };
        Signature {
            takes: takes.iter().map(taken).collect(),
            answers: Type::parse(answers),
            bounds: HashMap::from([("O".to_string(), vec!["Show".to_string()])]),
        }
    }

    #[test]
    fn how_near_a_function_is() {
        let step = |from: &str, to: &str| {
            let (from, to) = (Type::parse(from), Type::parse(to));
            (from.name.clone(), vec![Step { from, to }])
        };
        let steps = Steps {
            impls: HashMap::from([step("List<T>", "Iter<T>"), step("Int", "Show")]),
            parents: HashMap::from([step("Port", "Int")]),
        };
        for (query, takes, answers, want) in [
            (
                "Int, String -> Bool",
                &["String", "Int"][..],
                "Bool",
                Some(0),
            ),
            ("List<A> -> A", &["List<T>"], "T", Some(0)),
            ("List<Int> -> Int", &["List<T>"], "T", Some(1)),
            ("List<Int> -> String", &["List<T>"], "T", None),
            ("List<Int> -> Int", &["Iter<T>"], "T", Some(2)),
            ("List<A> -> Iter<A>", &["Iter<T>"], "List<T>", Some(2)),
            ("Port -> Int", &["Int"], "Int", Some(2)),
            ("Int -> Int", &["Int"], "Port", Some(2)),
            // An Int is no Port.
            ("Int -> Port", &["Int"], "Int", None),
            ("Int -> List<Port>", &["Int"], "List<Int>", None),
            ("Int -> List<Int>", &["Int"], "List<Port>", Some(2)),
            ("Int -> Port", &["Int"], "Port", Some(0)),
            ("Int -> Int", &["Int", "Bool?"], "Int", Some(0)),
            ("Int -> Int", &["Int", "Bool"], "Int", None),
            ("A, B -> A", &["T", "T"], "T", None),
            ("A, A -> A", &["T", "T"], "T", Some(0)),
            ("Port -> Unit", &["O"], "Unit", Some(2)),
            ("String -> Unit", &["O"], "Unit", None),
            ("A -> Int", &["Int"], "Int", None),
        ] {
            let search = Search::parse(query).unwrap();
            let own = of(takes, answers);
            assert_eq!(search.score(&own, &steps), want, "{query} for {own:?}");
        }
        assert_eq!(Search::parse("Map.get"), None);
        assert_eq!(Search::parse("(A -> B)"), None);
    }
}
