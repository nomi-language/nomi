//! The arms that a phrase or a noun needs to be written by a count.

use nomi_check::program::Meaning;
use nomi_check::rules::keywords::param_of;
use nomi_check::source::Locales;
use nomi_phrase::Text;
use nomi_syntax::ast::{KeywordDecl, NodeKind};
use nomi_syntax::token::Pos;

use super::{Action, Doc, REWRITE};

/// For the phrase or the noun at `cursor`, its text with an arm for each plural
/// category of its language, by each of its parameters that is an `Int`.
pub fn forms<'r>(doc: &Doc<'r>, cursor: Pos) -> Vec<Action<'r>> {
    let program = &doc.view.program;
    let found = doc.nodes.iter().find_map(|x| match &x.kind {
        NodeKind::KeywordDecl(of) => {
            let end = of.body.as_ref()?.head.span.end;
            let lines = x.head.pos.line..=end.line;
            lines.contains(&cursor.line).then_some((&x.head, &**of))
        }
        _ => None,
    });
    let Some((
        head,
        KeywordDecl {
            name,
            keyword,
            body: Some(body),
            params,
            ..
        },
    )) = found
    else {
        return Vec::new();
    };
    let decl = program.declared_by(doc.file, head.id);
    let types = decl.and_then(|x| match program.meaning(x) {
        Meaning::Function(x) => program.types.as_func(x.ty),
        _ => None,
    });
    let types = types.map_or(&[][..], |x| &x.params);
    let params = { params.iter().zip(types) }
        .map(|(x, ty)| (param_of(program, &x.name, *ty), String::new()))
        .collect::<Vec<_>>();
    let sources = &doc.view.sources;
    let english = Locales::default();
    let locales = sources.package(doc.file);
    let text = Text {
        text: &body.kind.value,
        name,
        params: Some(&params[..]).filter(|_| **keyword == *"phrase"),
        locale: locales.map_or(&english, |x| &x.locales).source.as_ref(),
    };
    let Some(data) = sources.locale_data().filter(|_| **keyword != *"embed") else {
        return Vec::new();
    };
    let place = doc.lines.offset(body.head.span.start)..doc.lines.offset(body.head.span.end);
    let indent = format!("{}    ", doc.indent(doc.lines.offset(head.pos)));
    let action = |(name, text): (String, String)| {
        let line = |x: &str| match x.is_empty() {
            true => "\n".to_string(),
            false => format!("{indent}{x}\n"),
        };
        let lines: String = text.split('\n').map(line).collect();
        let edit = doc.edit(place.clone(), format!("`\n{lines}{indent}`"));
        Action {
            title: format!("Add plural forms for `${name}`"),
            kind: REWRITE,
            of: Vec::new(),
            is_preferred: None,
            edit: doc.edits(vec![edit]),
        }
    };
    text.plural_forms(data).into_iter().map(action).collect()
}
