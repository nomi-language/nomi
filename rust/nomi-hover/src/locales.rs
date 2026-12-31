//! The texts of phrases and nouns. The hover of a declaration ends with its text
//! in the locale it is written in, and in each other locale that its package
//! lists. A place in the text itself says what the syntax there does, which
//! nomi-phrase writes.

use nomi_check::arena::DeclId;
use nomi_check::program::Meaning;
use nomi_check::rules::keywords;
use nomi_check::source::Locales;
use nomi_phrase::{language_name, Text, Translation};
use nomi_query as query;
use nomi_syntax::ast::{KeywordDecl, Param};
use nomi_syntax::shape::cast;

use crate::tree::declaration;
use crate::{At, Hover};

/// The texts of the phrase or the noun `decl`. A locale that has none of its
/// own says which one's it shows, and why.
pub(crate) fn texts(at: At, decl: DeclId) -> Option<String> {
    let path = declaration(at.program, at.sources, decl)?;
    let of = cast::<KeywordDecl>(path.last()?.shape)?;
    let file = at.program.decls[decl].file;
    let is_noun = &*of.keyword == "noun";
    let text = &*of.body.as_ref()?.kind.value;
    let english = Locales::default();
    let locales = at.sources.package(file).map_or(&english, |x| &x.locales);
    let own = keywords::texts_of(at.sources, file, locales, &of.name, text);
    let (source, language) = (&*locales.source, &*locales.language);
    let mut out = match is_noun {
        true => format!("**Forms by locale**\n\n`{source}` {language}, the source: nominative\n"),
        false => format!("**Text by locale**\n\n`{source}` {language}, the source\n"),
    };
    add_text(&mut out, text);
    for locale in &locales.listed {
        let tag = &*locale.tag;
        let is_translated = |tag: &str| own.is_translated(tag, is_noun);
        let mut head = format!("\n`{tag}` {}", language_name(tag));
        if locale.partial {
            head.push_str(" (partial)");
        }
        let why = match own.translation(tag, is_noun) {
            Translation::Current(forms) if is_noun => {
                let is_gender = |x: &&(&str, &str)| x.0 == nomi_phrase::GENDER;
                if let Some((_, gender)) = forms.iter().find(is_gender) {
                    head.push_str(&format!(", {gender}"));
                }
                out.push_str(&format!("{head}\n"));
                for (case, form) in forms.iter().filter(|x| !is_gender(x)) {
                    out.push_str(&format!("\n{case}\n"));
                    add_text(&mut out, form);
                }
                continue;
            }
            Translation::Current(text) => {
                out.push_str(&format!("{head}\n"));
                text.iter().for_each(|x| add_text(&mut out, x.1));
                continue;
            }
            Translation::Stale => format!("stale, translated from an older {language} text"),
            Translation::Unrecorded => {
                format!("the entry does not record the {language} text it was translated from")
            }
            Translation::NoText => "the entry has no `text`".to_string(),
            Translation::Missing if locale.partial || locales.falls_back(locale, is_translated) => {
                "no entry".to_string()
            }
            Translation::Missing => "no translation".to_string(),
        };
        let mut above = locale.above.iter().map(|x| &**x);
        let shows = above.find(|x| *x == source || is_translated(x));
        let shows = shows.unwrap_or(source);
        let what = if is_noun { "forms" } else { "text" };
        out.push_str(&format!("{head}: {why}; shows the `{shows}` {what}\n"));
    }
    Some(out.trim_end_matches('\n').to_string())
}

/// What the text of a phrase or a noun says at the place.
pub(crate) fn hover(at: At) -> Option<Hover> {
    let program = at.program;
    let around = query::nodes_at(&at.sources[at.file], at.pos);
    let mut own = around.iter().rev();
    let (head, of) = own.find_map(|x| Some((x.head, cast::<KeywordDecl>(x.shape)?)))?;
    let body = of.body.as_ref()?;
    let text = &*body.kind.value;
    let place = |i: usize| keywords::body_place(of, body.head.pos, i);
    let index = (0..=text.len()).find(|x| place(*x) == at.pos)?;
    let decl = program.declared_by(at.file, head.id);
    let types = decl.and_then(|x| match program.meaning(x) {
        Meaning::Function(x) => program.types.as_func(x.ty),
        _ => None,
    });
    let types = types.map_or(&[][..], |x| &x.params);
    let params = of.params.iter().zip(types);
    let params = params.map(|(x, ty)| (keywords::param_of(program, &x.name, *ty), param_doc(x)));
    let params: Vec<_> = params.collect();
    let english = Locales::default();
    let locales = at.sources.package(at.file);
    let locales = locales.map_or(&english, |x| &x.locales);
    let text = Text {
        text,
        name: &of.name,
        params: Some(&params[..]).filter(|_| &*of.keyword != "noun"),
        locale: &locales.source,
    };
    let (markdown, span) = text.help(at.sources.locale_data()?, index)?;
    Some(Hover {
        markdown,
        start: place(span.start),
        end: place(span.end),
    })
}

/// What the comments around a parameter say of it.
pub fn param_doc(of: &Param) -> String {
    let comments = &of.comments;
    let around = comments.before.iter().chain(&comments.trailing);
    let lines = around.filter_map(|x| x.text.trim().strip_prefix("//"));
    let lines = lines.map(|x: &str| x.trim_start_matches('/').trim());
    lines.collect::<Vec<_>>().join("\n")
}

/// Adds a text in a fence that is longer than any in it.
fn add_text(out: &mut String, text: &str) {
    let text = text.trim();
    let mut fence = "```".to_string();
    while text.contains(&fence) {
        fence.push('`');
    }
    out.push_str(&format!("\n{fence}\n{text}\n{fence}\n"));
}
