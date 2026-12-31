//! One completion: the place in the text and in the checked program, and what
//! a candidate becomes there.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use nomi_check::arena::{DeclId, FileId, TypeId};
use nomi_check::program::{Meaning, Means, Program, Target};
use nomi_check::source::Sources;
use nomi_check::types::Types;
use nomi_hover::signature::param_name;
use nomi_hover::{described, interface_function, tree, Described};
use nomi_syntax::ast::Param;
use nomi_syntax::token::Pos;

use crate::place::{Kind, Place, Word};
use crate::positions::Positions;
use crate::text::{self, Offsets};
use crate::{Asked, Import, Indent, Item, ItemKind, Outside};

/// Something that may stand at the cursor.
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub label: String,
    pub kind: ItemKind,
    /// What it names, which has the signature and the documentation that the
    /// candidate does not give.
    pub means: Option<Means>,
    /// How far away it is declared: 0 a local, 1 in the file, 2 imported or in
    /// a type, 3 not imported.
    pub locality: i8,
    /// Its place among those that nothing else ranks.
    pub order: usize,
    pub detail: String,
    pub doc: String,
    /// The type of its value, when `means` does not say.
    pub ty: Option<TypeId>,
    /// What it writes, when that is not the label.
    pub insert: Option<String>,
    /// What an editor matches in place of the label.
    pub filter: Option<String>,
    /// What it writes in an editor with snippets.
    pub snippet: Option<String>,
    /// Whether its later lines have their indentation.
    pub indented: bool,
    /// What a call must pass, of a function that no declaration of the program
    /// is.
    pub required: Option<Vec<String>>,
    /// Whether it is a function that is not to be called here.
    pub is_value: bool,
    pub import: Option<Import>,
    /// Whether it is before every other.
    pub first: bool,
}

impl Candidate {
    pub fn new(label: impl Into<String>, kind: ItemKind) -> Candidate {
        Candidate {
            label: label.into(),
            kind,
            means: None,
            locality: 2,
            order: 0,
            detail: String::new(),
            doc: String::new(),
            ty: None,
            insert: None,
            filter: None,
            snippet: None,
            indented: false,
            is_value: false,
            required: None,
            import: None,
            first: false,
        }
    }
}

/// A name that the cursor sees.
#[derive(Clone, Copy)]
pub(crate) struct Seen {
    pub means: Means,
    pub locality: i8,
}

pub(crate) struct Request<'a> {
    pub program: &'a Program,
    pub sources: &'a Sources,
    pub file: FileId,
    /// The text that the editor has.
    pub text: &'a str,
    pub offsets: Offsets,
    pub snippets: bool,
    pub packages: &'a [String],
    pub outside: &'a [Outside],
    /// Where the texts of the editor and of the program have the same.
    pub positions: Positions,
    /// The place in the program's text that has the names of the cursor's.
    pub pos: Pos,
    pub word: Word,
    pub place: Place<'a>,
    pub names: HashMap<&'a str, Seen>,
    /// The program's types, and those that the request makes of them.
    pub types: RefCell<Types>,
    /// The type that the place expects.
    pub expected: Option<TypeId>,
    /// Whether a longer word has more than the items.
    pub grows: Cell<bool>,
}

impl<'a> Request<'a> {
    pub fn new(asked: &Asked<'a>, word: Word, place: Place<'a>) -> Request<'a> {
        let Asked {
            program,
            sources,
            file,
            text,
            ..
        } = *asked;
        let positions = Positions::new(&sources[file].text, text);
        let pos = positions.around(asked.pos);
        let mut out = Request {
            program,
            sources,
            file,
            text,
            offsets: Offsets::new(text),
            snippets: asked.snippets,
            packages: asked.packages,
            outside: asked.outside,
            names: names(program, file, pos),
            positions,
            pos,
            word,
            place,
            types: RefCell::new(program.types.clone()),
            expected: None,
            grows: Cell::new(false),
        };
        out.expected = out.expected_type();
        out
    }

    /// What was typed of the word at the cursor.
    pub fn typed(&self) -> &'a str {
        &self.text[self.word.start..self.word.at]
    }

    pub fn at(&self) -> nomi_hover::At<'a> {
        nomi_hover::At {
            program: self.program,
            sources: self.sources,
            file: self.file,
            pos: self.pos,
        }
    }

    pub fn lookup(&self, name: &str) -> Option<Means> {
        self.names.get(name).map(|x| x.means)
    }

    pub fn name_of(&self, decl: DeclId) -> &'a str {
        self.program.text(self.program.decls[decl].name)
    }

    /// Whether the file may name `decl`.
    pub fn sees(&self, decl: DeclId) -> bool {
        let of = &self.program.decls[decl];
        self.program
            .sees(self.sources, self.file, of.visibility, of.file)
    }

    /// The blanks that the cursor's line starts with.
    pub fn indent(&self) -> &'a str {
        text::indent(self.text, self.word.start)
    }

    /// The parameters of the function `decl`, as it is written.
    pub fn params(&self, decl: DeclId) -> &'a [Param] {
        let path = tree::declaration(self.program, self.sources, decl).unwrap_or_default();
        let function = path.last().and_then(|x| tree::Function::of(x.shape));
        function.map_or(&[], |x| x.params)
    }

    /// The type of the value that a candidate is where it is written.
    pub fn candidate_type(&self, of: &Candidate) -> Option<TypeId> {
        let ty = match (of.ty, of.means) {
            (Some(ty), _) => ty,
            (None, means) => self.value_type(means?)?,
        };
        let types = self.types.borrow();
        match types.as_func(ty) {
            Some(function) if !self.expects_function() => Some(function.ret),
            _ => Some(ty),
        }
    }

    pub fn expects_function(&self) -> bool {
        let types = self.types.borrow();
        self.expected.is_some_and(|x| types.as_func(x).is_some())
    }

    pub fn described(&self, name: &str, means: Means) -> Described {
        described(self.at(), name, means)
    }

    pub fn render(&self, of: Candidate) -> Item {
        let (text, is_snippet) = self.written(&of);
        let (mut detail, mut doc) = (of.detail, of.doc);
        let lacks = detail.is_empty() || doc.is_empty();
        if let Some(means) = of.means.filter(|_| lacks) {
            // A module is named as the import has it: by its alias, and
            // `storage::testing` by its path.
            let name = match means {
                Means::Module(_) | Means::Directory(_) => &*of.label,
                _ => nomi_query::name_of(self.program, means).unwrap_or(&of.label),
            };
            let own = self.described(name, means);
            if detail.is_empty() {
                detail = own.signature;
            }
            if doc.is_empty() {
                doc = own.doc;
            }
        }
        let mut out = Item {
            label: of.label,
            kind: of.kind,
            detail,
            doc,
            filter: of.filter,
            text,
            is_snippet,
            start: self.word.start,
            end: self.word.end,
            indent: Indent::Default,
            import: of.import,
        };
        let is_field = matches!(self.place.kind, Kind::Field(_) | Kind::PatternField(_));
        if is_field && self.text[..self.word.start].ends_with(',') {
            // The formatter's space.
            out.text.insert(0, ' ');
        }
        if of.indented {
            out.indent = Indent::AsIs;
            // An editor gives the later lines of a snippet the indentation of
            // the line.
            if is_snippet && out.text.contains('\n') {
                let start = format!("\n{}", self.indent());
                out.text = out.text.replace(&start, "\n");
                out.indent = Indent::Adjust;
            }
        }
        out
    }

    /// What a candidate writes, and whether that is a snippet. A function gets
    /// a place for each argument that a call must pass.
    fn written(&self, of: &Candidate) -> (String, bool) {
        let base = of.insert.as_deref().unwrap_or(&of.label);
        if let Some(snippet) = &of.snippet {
            return match self.snippets {
                true => (snippet.clone(), true),
                false => (base.to_string(), false),
            };
        }
        match self.arguments(of) {
            None => (base.to_string(), false),
            Some(names) if !self.snippets => match names.is_empty() {
                true => (format!("{base}()"), false),
                false => (base.to_string(), false),
            },
            Some(names) => {
                let places = names.iter().enumerate();
                let places = places.map(|(i, x)| format!("${{{}:{}}}", i + 1, escaped(x)));
                let places: Vec<String> = places.collect();
                let text = format!("{}({})$0", escaped(base), places.join(", "));
                (text, true)
            }
        }
    }

    /// The parameters that a call of a candidate must pass, when it is called
    /// where the cursor is.
    fn arguments(&self, of: &Candidate) -> Option<Vec<String>> {
        let calls = matches!(
            self.place.kind,
            Kind::Expr | Kind::Statement | Kind::Member { .. } | Kind::Stage(_) | Kind::Boot
        );
        let rest = self.text[self.word.end..].trim_start_matches([' ', '\t']);
        if !calls || of.is_value || rest.starts_with('(') || self.expects_function() {
            return None;
        }
        if of.required.is_some() {
            return of.required.clone();
        }
        let Some(Means::Decl(decl)) = of.means else {
            return None;
        };
        let is_function = matches!(
            self.program.meaning(decl),
            Meaning::Function(_) | Meaning::Member(_)
        );
        if !is_function {
            return None;
        }
        // The checker writes the function of a `derive`.
        let decl = match self.program.decls[decl].node {
            Some(_) => decl,
            None => interface_function(self.program, decl)?,
        };
        let is_stage = match &self.place.kind {
            Kind::Stage(_) => true,
            Kind::Member { piped, .. } => piped.is_some(),
            _ => false,
        };
        let mut names = required(self.params(decl));
        if is_stage && !names.is_empty() {
            names.remove(0);
        }
        Some(names)
    }
}

/// The parameters without a default, by name.
pub(crate) fn required(params: &[Param]) -> Vec<String> {
    let params = params.iter().enumerate();
    let params = params.filter(|x| x.1.default.is_none());
    let name = |(i, x): (usize, &Param)| match param_name(x) {
        name if name.is_empty() => format!("arg{}", i + 1),
        name => name,
    };
    params.map(name).collect()
}

/// `text` where a snippet gives no character of it a meaning.
pub(crate) fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if matches!(c, '\\' | '$' | '}') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The names that `pos` sees.
fn names(program: &Program, file: FileId, pos: Pos) -> HashMap<&str, Seen> {
    let scope = &program.module_scope(file).names;
    let all = nomi_query::names_at(program, file, pos).into_iter();
    all.map(|x| {
        let is_own = |x: DeclId| program.decls[x].file == file;
        let of_file = scope.get(&x.name);
        let of_file = of_file.filter(|y| nomi_query::target(y.target) == Some(x.means));
        let locality = match (x.means, of_file) {
            (Means::Local(_) | Means::Param(_), _) => 0,
            (_, Some(binding)) => match binding.target {
                Target::Decl(decl) if is_own(decl) && !binding.imported => 1,
                _ => 2,
            },
            // A declaration in a block.
            (Means::Decl(decl), None) if is_own(decl) => 0,
            _ => 2,
        };
        let seen = Seen {
            means: x.means,
            locality,
        };
        (program.text(x.name), seen)
    })
    .collect()
}
