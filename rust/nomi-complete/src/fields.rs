//! The fields of a struct literal and of a struct pattern, the variants after
//! a `.`, and the arms that a `case` lacks.

use std::collections::{BTreeMap, HashSet};

use nomi_check::arena::{DeclId, TypeId};
use nomi_check::program::{DeclKind, Meaning, Means, Shape, Variant};
use nomi_check::types::TypeKind;
use nomi_syntax::ast::{
    AsPattern, Case, CaseBranch, EnumPattern, Node, NodeKind, OrPattern, Param, PatternBinding,
    PatternDestructure, StructFieldVal, StructLit, StructPattern, StructPatternField, TuplePattern,
    TypeExpr, TypeKind as Written, VariantKind,
};

use crate::place::{Hit, SENTINEL};
use crate::request::{escaped, Candidate, Request};
use crate::types::Has;
use crate::ItemKind;

impl<'a> Request<'a> {
    /// The fields that a struct literal does not write yet. Those that it must
    /// come first.
    pub fn literal_fields(&self, literal: &StructLit) -> Vec<Candidate> {
        let Some(hit) = &self.place.hit else {
            return Vec::new();
        };
        let Some(ty) = self.literal_type(hit, 1, literal) else {
            return Vec::new();
        };
        let ty = self.braced(ty);
        let fields = self.fields(ty);
        let may_lack: Vec<bool> = fields.iter().map(|x| x.has_default).collect();
        let patches = is_patch(hit, 1);
        let items = self.field_items(fields, Some(ty)).into_iter().enumerate();
        let items = items.filter(|x| !literal.fields.iter().any(|y| *y.name == *x.1.label));
        let item = |(i, x): (usize, Candidate)| Candidate {
            insert: Some(format!("{}: ", x.label)),
            order: i + if may_lack[i] && !patches { 1000 } else { 0 },
            ..x
        };
        items.map(item).collect()
    }

    /// The fields that a struct pattern does not name yet.
    pub fn pattern_fields(&self, pattern: &StructPattern) -> Vec<Candidate> {
        let hit = self.place.hit.as_ref();
        let Some(ty) = hit.and_then(|x| self.matched(x, 1)) else {
            return Vec::new();
        };
        let ty = self.braced(ty);
        let items = self.field_items(self.fields(ty), Some(ty));
        let items = items.into_iter().enumerate();
        let items = items.filter(|x| !pattern.fields.iter().any(|y| *y.name == *x.1.label));
        let item = |(i, x): (usize, Candidate)| Candidate {
            insert: Some(format!("{}:", x.label)),
            order: i,
            ..x
        };
        items.map(item).collect()
    }

    /// The type that the pattern `up` above the cursor matches: the one that
    /// it names, or the one of its place.
    fn matched(&self, hit: &Hit<'a>, up: usize) -> Option<TypeId> {
        let name = match (hit.above::<StructPattern>(up), hit.above::<EnumPattern>(up)) {
            (Some(x), _) => x.type_name.as_deref(),
            (_, Some(x)) => Some(&*x.variant),
            _ => None,
        };
        match name {
            Some(name) => self.named_in_pattern(hit, up, name),
            None => self.matched_with(hit, up),
        }
    }

    /// The type of what a pattern with the head `name` matches inside.
    fn named_in_pattern(&self, hit: &Hit<'a>, up: usize, name: &TypeExpr) -> Option<TypeId> {
        if let Written::DotVariantType(x) = &name.kind {
            return self.payload(self.matched_with(hit, up)?, &x.name);
        }
        let own = self.annotated(name);
        if let Some(own) = own.filter(|x| self.variants(*x).is_empty()) {
            return Some(own);
        }
        // `Shape.Rect`, or `Rect` alone.
        let written = nomi_check::print::spelled(name);
        if let Some((owner, variant)) = written.rsplit_once('.') {
            let of = self.lookup(owner).and_then(|x| self.type_named(x));
            if let Some(ty) = of.and_then(|x| self.payload(x, variant)) {
                return Some(ty);
            }
        }
        self.payload(self.matched_with(hit, up)?, variant_name(name))
    }

    /// The type of the value that the pattern `up` above the cursor is matched
    /// with.
    fn matched_with(&self, hit: &Hit<'a>, up: usize) -> Option<TypeId> {
        let field = hit.field(up);
        let around = hit.up(up + 1)?;
        if around.is::<CaseBranch>().is_some() && field == "pattern" {
            return self.type_of(hit.above::<Case>(up + 2)?.value.as_ref()?);
        }
        if let Some(x) = around.is::<PatternBinding>() {
            return (field == "pattern")
                .then(|| self.type_of(&x.value))
                .flatten();
        }
        if let Some(x) = around.is::<PatternDestructure>() {
            return (field == "pattern")
                .then(|| self.type_of(&x.value))
                .flatten();
        }
        if let Some(x) = around.is::<Param>() {
            return self.annotated(x.type_annotation.as_ref()?);
        }
        if around.is::<EnumPattern>().is_some() && field == "payload" {
            return self.matched(hit, up + 1);
        }
        if around.is::<AsPattern>().is_some() || around.is::<OrPattern>().is_some() {
            return self.matched_with(hit, up + 1);
        }
        if let Some(x) = around.is::<StructPatternField>() {
            let of = self.matched(hit, up + 2)?;
            return self.field(self.braced(of), &x.name).map(|x| x.ty);
        }
        let tuple = around.is::<TuplePattern>()?;
        let of = match tuple.flat {
            // `.V(a, b)`: the payload is the tuple.
            true => self.matched(hit, up + 2),
            false => self.matched_with(hit, up + 1),
        };
        self.item(of?, hit.up(up)?.index)
    }

    /// The type of the item `at` of the tuple `ty`, or of the tuple that it is
    /// over.
    fn item(&self, ty: TypeId, at: usize) -> Option<TypeId> {
        if let TypeKind::Tuple(items) = self.types.borrow().kind(ty) {
            return items.get(at).copied();
        }
        self.item(self.inner(ty)?, at)
    }

    /// The variants of the enum `ty`, in the order that it declares them.
    pub fn variants(&self, ty: TypeId) -> &'a [DeclId] {
        let decl = self.types.borrow().as_named(ty).map(|x| x.0);
        match decl
            .and_then(|x| self.program.type_decl(x))
            .map(|x| &x.shape)
        {
            Some(Shape::Enum { variants }) => variants,
            _ => &[],
        }
    }

    /// The variants that can follow a leading `.`: those of the enum that the
    /// place expects, or of every enum in scope. A name that several of them
    /// have is one item.
    pub fn after_dot(&self) -> Vec<Candidate> {
        let expected = self.expected.map_or(&[][..], |x| self.variants(x));
        if !expected.is_empty() {
            let variant = |x: &DeclId| Candidate {
                means: Some(Means::Decl(*x)),
                ty: self.expected,
                ..Candidate::new(self.name_of(*x), ItemKind::EnumMember)
            };
            return expected.iter().map(variant).collect();
        }
        let enums = self.names.values().filter_map(|x| match x.means {
            Means::Decl(x) if self.program.decls[x].kind == DeclKind::Enum => Some(x),
            _ => None,
        });
        let enums: HashSet<DeclId> = enums.collect();
        let mut enums: Vec<DeclId> = enums.into_iter().collect();
        let place = |x: DeclId| (self.program.decls[x].file, self.program.decls[x].pos);
        enums.sort_by_key(|x| (self.name_of(*x), place(*x)));
        let mut by_name: BTreeMap<&str, Vec<(DeclId, DeclId)>> = BTreeMap::new();
        for of in enums {
            if let Some(Shape::Enum { variants }) = self.program.type_decl(of).map(|x| &x.shape) {
                for &variant in variants {
                    let owners = by_name.entry(self.name_of(variant)).or_default();
                    owners.push((of, variant));
                }
            }
        }
        let item = |(name, owners): (&str, Vec<(DeclId, DeclId)>)| {
            let new = Candidate::new(name, ItemKind::EnumMember);
            if let [(_, variant)] = owners[..] {
                return Candidate {
                    means: Some(Means::Decl(variant)),
                    ..new
                };
            }
            let names: Vec<&str> = owners.iter().map(|x| self.name_of(x.0)).collect();
            let doc = |&(of, variant): &(DeclId, DeclId)| {
                let own = self.described(name, Means::Decl(variant));
                let mut out = format!("**{}**", self.name_of(of));
                if !own.signature.is_empty() {
                    out.push_str(&format!(": `{}`", own.signature));
                }
                if !own.doc.is_empty() {
                    out.push_str(&format!("\n\n{}", own.doc));
                }
                out
            };
            let docs: Vec<String> = owners.iter().map(doc).collect();
            Candidate {
                detail: format!("variant of {}", names.join(", ")),
                doc: docs.join("\n\n"),
                ..new
            }
        };
        by_name.into_iter().map(item).collect()
    }

    /// The arms that `case` does not have yet: one item that writes them all,
    /// and one for each. `skipped` is the arm that is being typed.
    pub fn arms(&self, case: &Case, skipped: usize) -> Vec<Candidate> {
        let ty = case.value.as_ref().and_then(|x| self.type_of(x));
        let all = ty.map_or(&[][..], |x| self.variants(x));
        if all.is_empty() {
            return self.pattern_heads();
        }
        let mut covered = HashSet::new();
        let arms = case.branches.iter().enumerate().filter(|x| x.0 != skipped);
        for (_, arm) in arms {
            if covers(&arm.kind.pattern, arm.kind.guard.is_some(), &mut covered) {
                return Vec::new();
            }
        }
        let missing = all.iter().filter(|x| !covered.contains(self.name_of(**x)));
        let missing: Vec<(&str, DeclId, &Variant)> = missing
            .filter_map(|x| match self.program.meaning(*x) {
                Meaning::Variant(variant) => Some((self.name_of(*x), *x, variant)),
                _ => None,
            })
            .collect();
        let mut out = Vec::new();
        if missing.len() > 1 {
            let (mut snippet, mut plain, mut next) = (Vec::new(), Vec::new(), 1);
            for (name, _, variant) in &missing {
                let pattern = self.pattern(name, variant, Some(&mut next));
                snippet.push(format!("{pattern} -> ${{{next}}}"));
                next += 1;
                plain.push(self.pattern(name, variant, None) + " -> ");
            }
            let line = format!("\n{}", self.indent());
            let of = ty.and_then(|x| self.types.borrow().as_named(x).map(|x| x.0));
            let of = of.map_or("", |x| self.name_of(x));
            out.push(Candidate {
                detail: format!("{} arms of {of}", missing.len()),
                insert: Some(plain.join(&line)),
                snippet: Some(snippet.join(&line)),
                filter: Some(missing[0].0.to_string()),
                locality: -1,
                indented: true,
                ty,
                ..Candidate::new("all missing arms", ItemKind::Snippet)
            });
        }
        for (i, (name, decl, variant)) in missing.iter().enumerate() {
            let mut next = 1;
            let pattern = self.pattern(name, variant, Some(&mut next));
            out.push(Candidate {
                means: Some(Means::Decl(*decl)),
                insert: Some(self.pattern(name, variant, None) + " -> "),
                snippet: Some(format!("{pattern} -> ${{{next}}}")),
                filter: Some(name.to_string()),
                order: i,
                locality: 0,
                ..Candidate::new(format!(".{name}"), ItemKind::EnumMember)
            });
        }
        out
    }

    /// The names in scope that a pattern can start with.
    pub fn pattern_heads(&self) -> Vec<Candidate> {
        self.in_scope(|x| {
            let Means::Decl(decl) = x else {
                return false;
            };
            let kind = self.program.decls[decl].kind;
            matches!(kind, DeclKind::Variant | DeclKind::Enum | DeclKind::Struct)
        })
    }

    /// The pattern of a variant, which binds what it holds. In a snippet each
    /// name is a place, numbered from `next`.
    pub(crate) fn pattern(&self, name: &str, of: &Variant, mut next: Option<&mut usize>) -> String {
        let mut binding = |name: &str| match &mut next {
            Some(next) => {
                **next += 1;
                format!("${{{}:{}}}", **next - 1, escaped(name))
            }
            None => name.to_string(),
        };
        let mut names = |fields: &[Has]| {
            let field = |x: &Has| match binding(&x.name) {
                own if own == x.name => format!("{own}:"),
                own => format!("{}: {own}", x.name),
            };
            let fields: Vec<String> = fields.iter().map(field).collect();
            format!(".{name}{{{}}}", fields.join(", "))
        };
        match of.kind {
            VariantKind::Bare => format!(".{name}"),
            VariantKind::Positional => format!(".{name}({})", binding("value")),
            VariantKind::Struct => {
                let file = self.file;
                names(&self.fields_with(file, &of.fields, &[], &[]))
            }
            VariantKind::Embedded => {
                let fields = of.embedded.map(|x| self.fields(x)).unwrap_or_default();
                match fields.is_empty() {
                    true => format!(".{name}({})", binding("value")),
                    false => names(&fields),
                }
            }
        }
    }
}

/// Whether the literal `up` above the cursor changes a value, which has the
/// fields that it leaves out: it has a spread, or is without a name in the
/// field of one that has.
fn is_patch(hit: &Hit, mut up: usize) -> bool {
    while let Some(literal) = hit.above::<StructLit>(up) {
        if literal.spread.is_some() {
            return true;
        }
        let in_field = hit.above::<StructFieldVal>(up + 1).is_some();
        if literal.type_name.is_some() || !in_field {
            return false;
        }
        up += 2;
    }
    false
}

/// Adds the variants that `pattern` matches, and answers whether it matches
/// every value.
fn covers<'t>(pattern: &'t Node, is_guarded: bool, covered: &mut HashSet<&'t str>) -> bool {
    match &pattern.kind {
        NodeKind::AsPattern(x) => return covers(&x.pattern, is_guarded, covered),
        NodeKind::WildcardPattern(_) => return !is_guarded,
        NodeKind::IdentPattern(x) => {
            let is_binding = !x.name.starts_with(|x: char| x.is_ascii_uppercase());
            if !is_guarded && is_binding && !x.name.contains(SENTINEL) {
                return true;
            }
            covered.insert(&x.name);
        }
        NodeKind::DotVariant(x) => {
            covered.insert(&x.name);
        }
        NodeKind::EnumPattern(x) => {
            covered.insert(variant_name(&x.variant));
        }
        NodeKind::StructPattern(x) => {
            covered.extend(x.type_name.as_ref().map(|x| variant_name(x)));
        }
        NodeKind::OrPattern(x) => {
            let mut all = x.alternatives.iter();
            return all.any(|x| covers(x, is_guarded, covered));
        }
        _ => {}
    }
    false
}

/// The variant that the head of a pattern names: `.Red`, `Red`, `Color.Red`.
fn variant_name(of: &TypeExpr) -> &str {
    match &of.kind {
        Written::DotVariantType(x) => &x.name,
        Written::SimpleType(x) => x.name.rsplit('.').next().unwrap_or(&x.name),
        Written::QualifiedType(x) => variant_name(&x.member),
        _ => "",
    }
}
