//! The type of a `Regex` literal: what its capture groups give.

use nomi_syntax::ast::{StringPart, TaggedString};

use crate::arena::TypeId;
use crate::known::Item;
use crate::types::TypeKind;

use super::{Checker, Ty};

/// A capture group, and whether a match may leave it out.
struct Group {
    name: String,
    optional: bool,
}

/// Reads the capture groups of a pattern in RE2's syntax, in the order they
/// open. A group may be left out under `?`, `*`, a repetition from 0 or one
/// side of a `|`, and so may every group in one that may be.
fn groups(pattern: &str) -> Vec<Group> {
    /// An open parenthesis, with how many groups were before it.
    struct Open {
        first: usize,
        alternates: bool,
    }
    let text: Vec<char> = pattern.chars().collect();
    let mut found: Vec<Group> = Vec::new();
    let mut open = vec![Open {
        first: 0,
        alternates: false,
    }];
    let mut at = 0;
    // The groups of the last thing a repetition could follow.
    let mut last = 0..0;
    while let Some(&c) = text.get(at) {
        at += 1;
        match c {
            '\\' => {
                if text.get(at) == Some(&'Q') {
                    at += 1;
                    while at < text.len() && text[at..].iter().take(2).ne(['\\', 'E'].iter()) {
                        at += 1;
                    }
                }
                at += 1;
                last = 0..0;
            }
            '[' => {
                at += usize::from(text.get(at) == Some(&'^'));
                at += usize::from(text.get(at) == Some(&']'));
                while text.get(at).is_some_and(|&x| x != ']') {
                    if text[at] == '\\' {
                        at += 1;
                    } else if text[at..].starts_with(&['[', ':']) {
                        while at < text.len() && !text[at..].starts_with(&[':', ']']) {
                            at += 1;
                        }
                        at += 1;
                    }
                    at += 1;
                }
                at += 1;
                last = 0..0;
            }
            '(' => {
                let rest: String = text[at..].iter().take(4).collect();
                let first = found.len();
                let named = ["?P<", "?<"].into_iter().find(|x| rest.starts_with(x));
                if let Some(prefix) = named {
                    at += prefix.len();
                    let name = text[at..].iter().take_while(|&&x| x != '>').collect();
                    found.push(Group {
                        name,
                        optional: false,
                    });
                } else if rest.starts_with('?') {
                    // `(?i)` and `(?:`
                    while text.get(at).is_some_and(|&x| x != ':' && x != ')') {
                        at += 1;
                    }
                    if text.get(at) == Some(&')') {
                        at += 1;
                        last = 0..0;
                        continue;
                    }
                    at += 1;
                } else {
                    found.push(Group {
                        name: String::new(),
                        optional: false,
                    });
                }
                open.push(Open {
                    first,
                    alternates: false,
                });
            }
            ')' if open.len() > 1 => {
                if let Some(closed) = open.pop() {
                    last = closed.first..found.len();
                    if closed.alternates {
                        // The group that holds the `|` is not under it.
                        let own = text_opens_capture(&found, &closed.first, &text, at);
                        for group in &mut found[closed.first + usize::from(own)..] {
                            group.optional = true;
                        }
                    }
                }
            }
            '|' => {
                if let Some(open) = open.last_mut() {
                    open.alternates = true;
                }
                last = 0..0;
            }
            '?' | '*' => {
                for group in &mut found[last.clone()] {
                    group.optional = true;
                }
            }
            '{' if text[at..].starts_with(&['0', ',']) || text[at..].starts_with(&['0', '}']) => {
                for group in &mut found[last.clone()] {
                    group.optional = true;
                }
                last = 0..0;
            }
            '+' | '{' => {}
            _ => last = 0..0,
        }
    }
    if open.len() == 1 && open[0].alternates {
        for group in &mut found {
            group.optional = true;
        }
    }
    found
}

/// Whether the parenthesis closed just before `end` is a capture's own, and
/// not `(?:`'s.
fn text_opens_capture(found: &[Group], first: &usize, text: &[char], end: usize) -> bool {
    let mut depth = 0;
    for at in (0..end).rev() {
        if at > 0 && text[at - 1] == '\\' {
            continue;
        }
        match text[at] {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    let plain = text.get(at + 1) != Some(&'?');
                    let named = text[at..].starts_with(&['(', '?', 'P', '<'])
                        || text[at..].starts_with(&['(', '?', '<']);
                    return (plain || named) && *first < found.len();
                }
            }
            _ => {}
        }
    }
    false
}

impl<'a> Checker<'_, 'a> {
    /// `ty`, what std's `Regex` handler returns, with the type of what the
    /// pattern's groups capture.
    pub(super) fn regex_literal(&mut self, x: &'a TaggedString, ty: TypeId) -> Ty {
        let &[regex, error] = self.args_of(ty, Item::Result)? else {
            return None;
        };
        let &[all] = self.args_of(regex, Item::Regex)? else {
            return None;
        };
        let &[optional] = self.args_of(all, Item::List)? else {
            return None;
        };
        let mut pattern = String::new();
        for part in &x.parts {
            match part {
                StringPart::Text(text) => pattern.push_str(&text.value),
                StringPart::Expr(_) => return None,
            }
        }
        let string = self.std(Item::String, &[])?;
        let groups = groups(&pattern);
        let types: Vec<TypeId> = groups
            .iter()
            .map(|x| if x.optional { optional } else { string })
            .collect();
        let captured = match (&groups[..], &types[..]) {
            ([], _) => self.unit(),
            (groups, _) if groups.iter().all(|x| !x.name.is_empty()) => {
                let names: Vec<_> = groups.iter().map(|x| self.intern(&x.name)).collect();
                let fields = names.into_iter().zip(types).collect();
                self.program().types.intern(TypeKind::Record(fields))
            }
            (_, &[only]) => only,
            (_, types) => self.program().types.tuple(types),
        };
        let regex = self.std(Item::Regex, &[captured])?;
        self.std(Item::Result, &[regex, error])
    }
}
