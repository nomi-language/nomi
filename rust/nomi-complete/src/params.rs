//! The type of a parameter from its name, `game: Game`.

use nomi_check::program::Means;

use crate::request::{Candidate, Request};

impl Request<'_> {
    /// At the name of a parameter, `name: Type` for each type in scope, under
    /// the name that the type gives. Every type is offered: an editor asks
    /// once, at the first letter, and matches the list itself after that.
    pub fn param_names(&self, typed: &str) -> Vec<Candidate> {
        let types = self.in_scope(|x| self.is_type(x)).into_iter();
        let named = types.map(|x| {
            let name = snake_case(&x.label);
            let ty = x.label.clone();
            let snippet = self.with_places(&x);
            Candidate {
                label: format!("{name}: {ty}"),
                insert: Some(format!("{name}: {ty}")),
                snippet: snippet.map(|x| format!("{name}: {x}")),
                first: name == typed,
                filter: Some(name),
                is_value: true,
                ..x
            }
        });
        named.filter(|x| x.filter.as_deref() != Some("")).collect()
    }

    /// The type that the name of a parameter names, before the other types.
    pub fn param_type(&self, name: &str) -> Option<Candidate> {
        let ty = pascal_case(name);
        let (label, seen) = self.names.get_key_value(&*ty)?;
        let of = Candidate {
            means: Some(seen.means),
            locality: 1,
            first: true,
            is_value: true,
            ..Candidate::new(*label, self.kind(seen.means))
        };
        // The formatter's space after the `:`.
        let space = match self.text[..self.word.start].ends_with(':') {
            true => " ",
            false => "",
        };
        let snippet = self.with_places(&of).map(|x| format!("{space}{x}"));
        self.is_type(seen.means).then(|| Candidate {
            insert: Some(format!("{space}{ty}")),
            snippet,
            filter: (!space.is_empty()).then(|| ty.clone()),
            ..of
        })
    }

    /// A generic type with a place for each argument.
    fn with_places(&self, of: &Candidate) -> Option<String> {
        let Some(Means::Decl(decl)) = of.means else {
            return None;
        };
        let count = self.program.type_decl(decl)?.params.len();
        let places: Vec<String> = (1..=count).map(|x| format!("${{{x}}}")).collect();
        (count > 0).then(|| format!("{}<{}>", of.label, places.join(", ")))
    }
}

/// `UserId` for `user_id`.
fn pascal_case(name: &str) -> String {
    let words = name.split('_').filter_map(|x| {
        let first = x.chars().next()?;
        Some(first.to_uppercase().chain(x[first.len_utf8()..].chars()))
    });
    words.flatten().collect()
}

/// `user_id` for `UserId`. A run of capitals is one word: `http_client`.
pub(crate) fn snake_case(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = String::new();
    for (i, c) in name.char_indices() {
        if c.is_ascii_uppercase() && i > 0 {
            let before = bytes[i - 1];
            let starts = bytes.get(i + 1).is_some_and(u8::is_ascii_lowercase);
            let after_word = before.is_ascii_lowercase() || before.is_ascii_digit();
            if after_word || before.is_ascii_uppercase() && starts {
                out.push('_');
            }
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_and_a_parameter_have_each_others_name() {
        assert_eq!(pascal_case("user_id"), "UserId");
        assert_eq!(snake_case("UserId"), "user_id");
        assert_eq!(snake_case("HTTPClient"), "http_client");
    }
}
