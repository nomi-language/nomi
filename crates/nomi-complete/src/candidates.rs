//! What each kind of place offers.

use nomi_check::program::{DeclKind, Means};
use nomi_syntax::ast::{Node, StructLit};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_resilient;

use crate::keywords::{EXPRESSION, STATEMENT, TOP_LEVEL};
use crate::literals::body_at;
use crate::place::{self, Kind, Place, Word};
use crate::request::{Candidate, Request};
use crate::stubs;
use crate::text::{self, Offsets};
use crate::{Asked, Completion, ItemKind};

/// What can stand at the cursor, or None where nothing is to be offered: in a
/// comment, after a character that opened the completion and leads nowhere.
pub fn complete(asked: &Asked) -> Option<Completion> {
    let at = Offsets::new(asked.text).of(asked.pos)?;
    // An editor that closes the `{` says that the `}` was typed.
    let trigger = match asked.trigger {
        "}" => "{",
        x => x,
    };
    if !text::may_open(asked.trigger, asked.text, at) {
        return None;
    }
    let (start, end) = text::word_bounds(asked.text, at);
    let word = Word { start, at, end };
    let body = body_at(asked.text, at);
    if body.is_none() && matches!(trigger, "\"" | "`") {
        return None;
    }
    if body.is_none() {
        if let Some((site, word)) = stubs::site(asked.text, word) {
            let place = Place {
                kind: Kind::Impl(site),
                hit: None,
                param: None,
            };
            return Request::new(asked, word, place).answer(trigger);
        }
    }
    let parsed = place::parse(asked.text, word, true);
    let request = Request::new(asked, word, place::place(&parsed, asked.text, word));
    if let Some(body) = body {
        return Some(Completion {
            items: request.in_literal(&body),
            is_incomplete: false,
        });
    }
    let as_block = match &request.place.kind {
        Kind::Field(literal) => request.is_key(literal).then_some(false).or_else(|| {
            let is_open = trigger.is_empty() && request.opens_a_block(literal);
            is_open.then_some(true)
        }),
        _ => None,
    };
    let request = match as_block {
        None => request,
        Some(false) => request.with(Kind::Expr),
        Some(true) => {
            // The `{` is as likely a block's.
            let parsed = place::parse(asked.text, word, false);
            let place = place::place(&parsed, asked.text, word);
            return Request::new(asked, word, place).answer(trigger);
        }
    };
    request.answer(trigger)
}

impl<'a> Request<'a> {
    fn with(mut self, kind: Kind<'a>) -> Request<'a> {
        self.place.kind = kind;
        self.expected = self.expected_type();
        self
    }

    fn answer(&self, trigger: &str) -> Option<Completion> {
        let opens = match trigger {
            "{" | "," => matches!(self.place.kind, Kind::Field(_) | Kind::PatternField(_)),
            ":" => matches!(self.place.kind, Kind::Type(_)),
            _ => true,
        };
        if !opens {
            return None;
        }
        let items = self.items(self.candidates());
        Some(Completion {
            items,
            is_incomplete: self.grows.get(),
        })
    }

    /// Whether what looks like a field of `literal` is a key of a map: after
    /// the spread of one, or in a `{` where no struct is expected.
    fn is_key(&self, literal: &StructLit) -> bool {
        if let Some(spread) = &literal.spread {
            let ty = self.type_of(spread);
            let decl = ty.and_then(|x| self.types.borrow().as_named(x).map(|x| x.0));
            return decl.is_some_and(|x| self.program.known.is(x, nomi_check::known::Item::Map));
        }
        literal.type_name.is_none() && self.has_no_fields(literal)
    }

    fn has_no_fields(&self, literal: &StructLit) -> bool {
        let hit = self.place.hit.as_ref();
        let ty = hit.and_then(|x| self.literal_type(x, 1, literal));
        ty.is_none_or(|x| self.fields(self.braced(x)).is_empty())
    }

    /// Whether the `{` of `literal` may be a block's: nothing names a struct,
    /// and no field can follow.
    fn opens_a_block(&self, literal: &StructLit) -> bool {
        let is_bare = literal.type_name.is_none() && literal.spread.is_none();
        is_bare && literal.fields.len() <= 1 && self.literal_fields(literal).is_empty()
    }

    fn candidates(&self) -> Vec<Candidate> {
        let mut out = Vec::new();
        match &self.place.kind {
            Kind::Nothing => {}
            Kind::TopLevel => out = self.keywords(TOP_LEVEL),
            Kind::Statement => {
                out = self.values();
                out.extend(self.keywords(&[STATEMENT, EXPRESSION].concat()));
                out.extend(self.constructors());
                out.extend(self.import_candidates(true));
            }
            Kind::Expr => {
                out = self.values();
                out.extend(self.keywords(EXPRESSION));
                out.extend(self.old());
                out.extend(self.constructors());
                out.extend(self.named_arguments());
                out.extend(self.import_candidates(true));
            }
            Kind::Stage(piped) => out = self.stages(piped),
            Kind::Boot => {
                out = self.boots();
                out.extend(self.values());
            }
            Kind::ParamName => {
                out = self.param_names(self.place.param.as_deref().unwrap_or_default());
            }
            Kind::Type(Some(module)) => {
                if let Some(Means::Module(file)) = self.lookup(module) {
                    out = self.members(file, |x| self.is_type(Means::Decl(x)));
                }
            }
            Kind::Type(None) => {
                let param = self.place.param.as_deref();
                out.extend(param.and_then(|x| self.param_type(x)));
                out.extend(self.in_scope(|x| self.is_type(x) || self.is_import(x)));
                out.extend(self.import_candidates(false));
            }
            Kind::Pattern => out = self.pattern_heads(),
            Kind::Arm(case, branch) => out = self.arms(case, *branch),
            Kind::Variant { clock: true } => {
                let variant = |x: &str| Candidate {
                    detail: "variant of Clock".to_string(),
                    ..Candidate::new(x, ItemKind::EnumMember)
                };
                out = ["Virtual", "System"].map(variant).into();
            }
            Kind::Variant { clock: false } => out = self.after_dot(),
            Kind::Member { object, with, .. } => out = self.after(object, *with),
            Kind::Field(literal) => out = self.literal_fields(literal),
            Kind::PatternField(pattern) => out = self.pattern_fields(pattern),
            Kind::ImportPath(import, at) => out = self.import_path(import, *at),
            Kind::ImportName(import) => out = self.import_names(import),
            Kind::Group(has) => out = self.group_lines(has),
            Kind::Path(path) => out = self.path_segments(path),
            Kind::DeriveInterface(of) => out = self.derivable(&self.nodes(), *of),
            Kind::Impl(site) => out = self.stubs(site),
            Kind::DeriveType(of) => out = self.derive_types(&self.nodes(), of),
        }
        out
    }

    /// The declarations of the editor's text.
    fn nodes(&self) -> Vec<Node> {
        parse_resilient(&lex(self.text.as_bytes())).nodes
    }

    /// Whether `means` is a module that the file imports.
    fn is_import(&self, means: Means) -> bool {
        matches!(means, Means::Module(file) if file != self.file)
    }

    /// The `boot` of each entry that the file names, for the `boot` of a group.
    fn boots(&self) -> Vec<Candidate> {
        let program = self.program;
        let Some(boot) = program.names.find("boot") else {
            return Vec::new();
        };
        let boot_of = |file| {
            let binding = program.module_scope(file).names.get(&boot)?;
            let decl = binding.target.decl()?;
            let is_function = program.decls[decl].kind == DeclKind::Function;
            is_function.then_some(decl)
        };
        let item = |label: String, decl| Candidate {
            means: Some(Means::Decl(decl)),
            locality: -1,
            ..Candidate::new(label, ItemKind::Function)
        };
        let mut out = Vec::new();
        for (name, binding) in &program.module_scope(self.file).names {
            if let Some(Means::Module(file)) = nomi_query::target(binding.target) {
                let name = program.text(*name);
                out.extend(boot_of(file).map(|x| Candidate {
                    filter: Some(name.to_string()),
                    ..item(format!("{name}.boot"), x)
                }));
            }
        }
        out.extend(boot_of(self.file).map(|x| item("boot".to_string(), x)));
        out
    }
}
