//! The arguments of a call by their names.

use nomi_check::print::spelled;
use nomi_check::program::{Meaning, Means};
use nomi_hover::types::is_self;
use nomi_syntax::ast::{Binary, Call, Ident, Node, NodeKind};

use crate::request::{escaped, Candidate, Request};
use crate::types::places;
use crate::ItemKind;

impl Request<'_> {
    /// The parameters that no argument of the call around the cursor fills
    /// yet. One with a default is before every other candidate, since a name
    /// is what skips to it.
    pub fn named_arguments(&self) -> Vec<Candidate> {
        self.lacking().unwrap_or_default()
    }

    fn lacking(&self) -> Option<Vec<Candidate>> {
        let hit = self.place.hit.as_ref()?;
        hit.above::<Ident>(0)?;
        let call = hit.above::<Call>(1).filter(|_| hit.field(0) == "args")?;
        let decl = self.callee(&call.func)?;
        let params = self.params(decl);
        let ty = self.value_type(Means::Decl(decl));
        let types = match self.program.meaning(decl) {
            Meaning::Function(_) | Meaning::Member(_) => {
                let types = self.types.borrow();
                ty.and_then(|x| types.as_func(x)).map(|x| x.params.to_vec())
            }
            _ => None,
        };
        let types = types.unwrap_or_default();
        let pipe = hit.above::<Binary>(2).filter(|x| x.op.0 == "|>");
        let piped = usize::from(pipe.is_some() && hit.field(1) == "right");
        let at = hit.up(0)?.index;
        let args = call.args.iter().enumerate();
        // A positional argument after the cursor's moves with it.
        let written =
            args.filter(|(i, x)| *i < at || *i > at && matches!(x.kind, NodeKind::NamedArg(_)));
        let written: Vec<Node> = written.map(|x| x.1.clone()).collect();
        let names: Vec<&str> = params.iter().map(|x| &*x.name).collect();
        let filled = places(&written, piped, &names, params.len());
        let mut out = Vec::new();
        for (i, param) in params.iter().enumerate() {
            let annotation = param.type_annotation.as_deref();
            // Each impl gives a parameter of the type `self` its own name.
            let has_name = !param.name.is_empty()
                && param.destructure.is_none()
                && &*param.name != "self"
                && !annotation.is_some_and(is_self);
            if i < piped || filled.contains(&Some(i)) || !has_name {
                continue;
            }
            let ty = match (annotation, types.get(i)) {
                (Some(ty), _) => spelled(ty),
                (None, Some(ty)) => self.shown(*ty),
                (None, None) => String::new(),
            };
            let name = &param.name;
            let is_optional = param.default.is_some();
            let note = if is_optional { " (optional)" } else { "" };
            out.push(Candidate {
                filter: Some(name.to_string()),
                insert: Some(format!("{name}: ")),
                snippet: Some(format!("{}: ${{1}}", escaped(name))),
                order: i,
                is_value: true,
                first: is_optional,
                detail: format!("named argument {name}: {ty}{note}"),
                ..Candidate::new(format!("{name}:"), ItemKind::Property)
            });
        }
        Some(out)
    }
}
