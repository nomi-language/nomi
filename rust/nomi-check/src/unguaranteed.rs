//! What is said of a value whose type says only what it implements: one of a
//! type parameter, of an interface, or a default body's `self`.
//!
//! Such a type has what its bounds or its interfaces ask for and nothing
//! else, whatever the values it holds have.

use crate::arena::{DeclId, ParamId, TypeId};
use crate::misfit::article;
use crate::names::Name;
use crate::program::Program;
use crate::types::TypeKind;

/// What a value is, as a message names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// It has no name to give.
    Value,
    Named(Box<str>),
    /// A field of a type that `derive`s an interface.
    Field {
        interface: Name,
        ty: Name,
        part: Box<str>,
    },
}

/// A value asked for an interface that its type does not say it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unguaranteed {
    pub subject: Subject,
    /// Whether the value holds values of the type, and is not one itself.
    pub holds: bool,
    pub ty: TypeId,
    pub interface: DeclId,
    pub whose: Whose,
    /// What to write instead.
    pub help: Box<str>,
}

/// Whose type it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    /// A type parameter that this bounds, as a message names it.
    Param(Box<str>),
    /// The implementor that a default body of this interface runs for.
    Implementor(DeclId),
    /// An interface's.
    Interface,
}

/// An interface's function that needs to know whose it is, asked of a value
/// that may be of any type with the interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unknowable {
    /// The type of the value.
    pub ty: TypeId,
    pub interface: DeclId,
    pub function: Name,
    pub needs: Needs,
    pub by: By,
    pub help: Box<str>,
}

/// What asks for the function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum By {
    /// A call of it on this value.
    Call(Subject),
    /// An operator on this value.
    Operator(Subject, Box<str>),
    /// A type parameter with this bound.
    Bound(TypeId),
}

/// What a function has of its interface's `self` beside one parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Returns,
    /// This many parameters.
    Several(usize),
    /// No parameter.
    Nothing,
    /// This parameter holds it in another type.
    Holds(Option<Name>),
}

impl Subject {
    fn text(&self, program: &Program) -> String {
        match self {
            Subject::Value => "this value".into(),
            Subject::Named(name) => format!("`{name}`"),
            Subject::Field {
                interface,
                ty,
                part,
            } => format!(
                "`derive {} for {}`: field `{part}`",
                program.text(*interface),
                program.text(*ty)
            ),
        }
    }
}

impl Unguaranteed {
    pub(crate) fn message(&self, program: &Program) -> String {
        let subject = self.subject.text(program);
        let holds = self.holds || matches!(self.subject, Subject::Field { .. });
        let ty = program.display(self.ty);
        let members = program.members_of(self.ty);
        let interface = |beside: &[DeclId]| program.display_beside(self.interface, beside);
        let is = |article: &str| match holds {
            true => "holds values of".to_string(),
            false => format!("is {article}"),
        };
        match &self.whose {
            Whose::Param(owner) => {
                let interface = interface(&members);
                format!(
                    "{subject} {} `{ty}`, and {owner} does not require {interface} of `{ty}`",
                    is("a")
                )
            }
            Whose::Implementor(of) => format!(
                "{subject} is a `self`, and {} does not require {} of its implementors",
                program.text(program.decls[*of].name),
                interface(&[*of])
            ),
            Whose::Interface => {
                let interface = interface(&members);
                let why = match &*interface {
                    "Comparable" => ": values of different types have no order",
                    _ => "",
                };
                format!(
                    "{subject} {} `{ty}`, and {ty} does not require {interface} of its \
                     implementors{why}",
                    is(article(&ty))
                )
            }
        }
    }
}

impl Unknowable {
    pub(crate) fn args(&self, program: &Program) -> Vec<String> {
        let mut args = vec![self.function(program)];
        if let By::Operator(_, op) = &self.by {
            args.push(op.to_string());
        }
        args
    }

    fn function(&self, program: &Program) -> String {
        let interface = program.text(program.decls[self.interface].name);
        format!("{interface}.{}", program.text(self.function))
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let function = self.function(program);
        let shown = program.display(self.ty);
        // A conjunction is named whole, and an interface by its name.
        let held = match program.types.kind(self.ty) {
            TypeKind::Named(decl, _) => program.text(program.decls[*decl].name).to_string(),
            _ => shown.clone(),
        };
        let value = |x: &Subject| match x {
            Subject::Value => "a value".to_string(),
            x => x.text(program),
        };
        let one = article(&held);
        match &self.by {
            By::Call(subject) => format!(
                "`{function}` cannot be called on {}, {one} `{held}`: {}",
                value(subject),
                self.why(program, &held, None)
            ),
            By::Operator(subject, op) => format!(
                "`{op}` cannot compare {}, {one} `{held}`: {}",
                value(subject),
                self.why(program, &held, Some("its two operands"))
            ),
            By::Bound(bound) => format!(
                "`{shown}` does not meet the bound `{}`, since `{function}` cannot be called on \
                 {} `{shown}` value: {}",
                program.display(*bound),
                article(&shown),
                self.why(program, &shown, None)
            ),
        }
    }

    fn why(&self, program: &Program, held: &str, several: Option<&str>) -> String {
        let one = article(held);
        match self.needs {
            Needs::Returns => format!(
                "its result is `self`, the implementor's own type, and {one} `{held}` value does \
                 not say which implementor it holds"
            ),
            Needs::Several(count) => {
                let parts = match several {
                    Some(x) => x.to_string(),
                    None => format!("its {count} `self` arguments"),
                };
                format!(
                    "{parts} must be one implementing type, and `{held}` values may hold \
                     different ones"
                )
            }
            Needs::Nothing => format!(
                "it has no `self` parameter, and {one} `{held}` value does not say which \
                 implementor runs it"
            ),
            Needs::Holds(param) => format!(
                "its parameter `{}` holds `self` values, which must be the implementor's own \
                 type, and {one} `{held}` value does not say which implementor it holds",
                param.map_or("_", |x| program.text(x))
            ),
        }
    }
}

impl Program {
    /// The interfaces that `ty`, a type parameter or an interface's type,
    /// says its values have.
    pub(crate) fn members_of(&self, ty: TypeId) -> Vec<DeclId> {
        let of = match self.types.kind(ty) {
            &TypeKind::Param(x) => self.bounds_of_param(x),
            _ => self.interfaces_of(ty).unwrap_or_default(),
        };
        let of = of.into_iter();
        of.filter_map(|x| self.as_interface(x).map(|x| x.0))
            .collect()
    }

    fn bounds_of_param(&self, param: ParamId) -> Vec<TypeId> {
        self.types.params[param].bounds.clone()
    }

    /// What a function has of its interface's `self` that a value of the
    /// interface cannot say.
    pub(crate) fn needs_implementor(&self, member: DeclId, this: ParamId) -> Option<Needs> {
        let crate::program::Meaning::Member(of) = self.meaning(member) else {
            return None;
        };
        let mentions = |ty: TypeId| {
            let mut found = false;
            self.types.walk(ty, &mut |x| {
                found |= matches!(x, TypeKind::Param(x) if *x == this);
            });
            found
        };
        let is_self = |ty: TypeId| *self.types.kind(ty) == TypeKind::Param(this);
        let own = of.params.iter().filter(|x| is_self(**x)).count();
        if of.ret.is_some_and(mentions) {
            return Some(Needs::Returns);
        }
        match own {
            0 => return Some(Needs::Nothing),
            1 => {}
            _ => return Some(Needs::Several(own)),
        }
        let mut holds = of.params.iter().zip(&of.param_names);
        let holds = holds.find(|(x, _)| !is_self(**x) && mentions(**x));
        holds.map(|x| Needs::Holds(*x.1))
    }

    /// The first function of `interface` that no value of it can call.
    pub(crate) fn unknowable(&self, interface: DeclId) -> Option<(Name, Needs)> {
        use crate::program::Shape;
        let of = self.type_decl(interface)?;
        let Shape::Interface { self_param, .. } = of.shape else {
            return None;
        };
        let members = self.decls.iter();
        let mut members = members.filter(|x| {
            x.1.parent == Some(interface) && x.1.kind == crate::program::DeclKind::Member
        });
        members.find_map(|(id, x)| Some((x.name, self.needs_implementor(id, self_param)?)))
    }
}
