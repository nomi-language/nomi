//! The custom currencies that a program names, each of which its package lists
//! in `[money].custom_currencies` (vmhost/currencies.go).

use std::path::Path;

use nomi_check::arena::FileId;
use nomi_check::diagnostic::Severity;
use nomi_check::render::Report;
use nomi_project::{files, Manifest, Settings};
use nomi_syntax::ast::*;
use nomi_syntax::token::Pos;
use nomi_text::{quote::quote, suggest};

use super::Pass;
use crate::std::locale_data;
use crate::syntax::At;

/// What a message names of a package.
struct Listed {
    currencies: Vec<String>,
    toml: String,
}

/// A call of `Currency.custom` that always makes one currency.
struct Fixed {
    place: (FileId, Pos, Pos),
    /// As a message writes it.
    call: String,
    currency: String,
}

fn written(currency: &str) -> String {
    format!("write Currency\"{currency}\", which the compiler checks")
}

impl Pass<'_, '_> {
    /// Why the package of `file` may not name `currency`, which it does not
    /// list, and the one it lists that was likely meant.
    pub(super) fn unlisted(
        &self,
        file: FileId,
        currency: &str,
    ) -> Option<(String, Option<String>)> {
        let of = self.listed(file)?;
        if of.currencies.iter().any(|x| x == currency) {
            return None;
        }
        let toml = &of.toml;
        let why = format!(
            "`{currency}` is a custom currency this package does not list: add it to \
             [money].custom_currencies in {toml}"
        );
        let code = |x: &str| x.split(':').next().map(String::from);
        let mut same = of.currencies.iter().filter(|x| code(x) == code(currency));
        let mut near = of.currencies.iter();
        let meant = same.next();
        let meant = meant.or_else(|| near.find(|x| suggest::distance(currency, x) == 1));
        let hint = meant.map(|x| format!("did you mean `{x}`? {toml} lists it"));
        Some((why, hint))
    }

    /// What the package of `file` lists. None for one that no manifest is
    /// above, and for one of another package whose place on a disk is not
    /// known.
    fn listed(&self, file: FileId) -> Option<Listed> {
        let path = self.path(file);
        let path = Path::new(&path);
        if !path.is_absolute() {
            let is_own = self.world.sources[file].package.is_empty();
            return self.setting.manifest.filter(|_| is_own).map(|x| Listed {
                currencies: x.custom_currencies.clone(),
                toml: "nomi.toml".into(),
            });
        }
        let root = files::root_of(path, None);
        let settings = Settings::of_command(locale_data);
        let manifest = Manifest::load(&root, &settings).ok()??;
        let at = root.join("nomi.toml");
        let own = Path::new(self.setting.root);
        Some(Listed {
            currencies: manifest.custom_currencies,
            toml: at.strip_prefix(own).unwrap_or(&at).display().to_string(),
        })
    }

    /// The errors of the calls of `Currency.custom` with a code and digits
    /// that are written out, which are as fixed as a literal.
    pub(super) fn currency_calls(&self, files: &[FileId]) -> Vec<Report> {
        let mut out = Vec::new();
        for &file in files {
            let nodes = self.world.nodes_of(file);
            let mut of: Vec<_> = nodes.filter_map(|x| self.currency_call(file, x)).collect();
            of.sort_by_key(|x| x.pos);
            out.extend(of);
        }
        out
    }

    fn currency_call(&self, file: FileId, at: At<'_>) -> Option<Report> {
        let Fixed {
            place,
            call,
            currency,
        } = self.fixed(file, at)?;
        let (why, near) = self.unlisted(file, &currency)?;
        let hints = near.into_iter().chain([written(&currency)]);
        Some(self.report(place, "unlisted-currency", format!("{call}: {why}"), hints))
    }

    /// What an editor says of the other such calls in `file`: a literal is
    /// checked, and says the same.
    pub(super) fn currency_hints(&self, file: FileId) -> Vec<Report> {
        let hint = |x| {
            let Fixed {
                place,
                call,
                currency,
            } = self.fixed(file, x)?;
            if self.unlisted(file, &currency).is_some() {
                return None;
            }
            let message = format!("{call} makes a fixed currency: {}", written(&currency));
            let mut out = self.report(place, "custom-currency-call", message, []);
            out.severity = Severity::Warning;
            Some(out)
        };
        let mut out: Vec<_> = self.world.nodes_of(file).filter_map(hint).collect();
        out.sort_by_key(|x| x.pos);
        out
    }

    /// The call at `at`, when it is of `Currency.custom` and its arguments
    /// are written out and right.
    fn fixed(&self, file: FileId, at: At<'_>) -> Option<Fixed> {
        let call = at.is::<Call>()?;
        let NodeKind::FieldAccess(callee) = &call.func.kind else {
            return None;
        };
        let NodeKind::TypeIdent(owner) = &callee.object.kind else {
            return None;
        };
        if &*callee.field.kind.name != "custom" || !self.is_custom(file, at) {
            return None;
        }
        let [first, second] = &call.args[..] else {
            return None;
        };
        let (mut code, mut digits) = (None, None);
        for (arg, name) in [(first, "code"), (second, "minor_digits")] {
            let (name, value) = match &arg.kind {
                NodeKind::NamedArg(x) => (&*x.name, &*x.value),
                _ => (name, arg),
            };
            match (name, &value.kind) {
                ("code", NodeKind::StringLit(x)) if !x.raw && !x.triple => code = Some(&*x.value),
                ("minor_digits", NodeKind::IntLit(x)) => digits = Some(&x.value),
                _ => {}
            }
        }
        let (code, digits) = (code?, digits?);
        let currency = format!("{code}:{digits}");
        if nomi_locale::custom_currency_problem(locale_data(), &currency).is_some() {
            return None;
        }
        let quoted = quote(code.as_bytes());
        Some(Fixed {
            place: (file, callee.object.head.pos, at.head.span.end),
            call: format!("{}.custom({quoted}, {digits})", owner.name),
            currency,
        })
    }

    /// Whether the call at `at` is of std's `Currency.custom`.
    fn is_custom(&self, file: FileId, at: At<'_>) -> bool {
        let p = self.world.program.borrow();
        let found = p.elaboration.calls.get(&(file, at.head.id));
        let decl = found.and_then(|x| x.decl);
        decl.is_some_and(|x| {
            let decl = &p.decls[x];
            &*self.world.sources[decl.file].module == "std/currency"
                && p.text(decl.name) == "custom"
        })
    }
}
