//! How a tree is walked without naming its node types.
//!
//! Every node and every record a node holds is a [`Shape`]: a name and its
//! fields in source order, each seen as a [`View`]. The declarations in
//! [`crate::ast`] generate the implementations, so a walk written here
//! reaches each field of each type.

use std::any::Any;

use nomi_num::Int;

use crate::ast::{Head, ItemComments, Trivia, TriviaKind};
use crate::token::{DollarRef, Pos};

/// A node's kind, or a record a node holds.
pub trait Shape: Any {
    fn name(&self) -> &'static str;

    /// Whether this is a node of its own, which a stray comment can be
    /// attached to. A record, such as a parameter, is a part of its node.
    fn is_node(&self) -> bool;

    /// Calls `visit` with each field's name and value, in order.
    fn fields<'a>(&'a self, visit: &mut dyn FnMut(&'static str, View<'a>));

    /// Calls `visit` with each node the fields hold, however a list or a
    /// record wraps it, and nothing below that node.
    fn nodes_mut(&mut self, visit: &mut dyn FnMut(&mut Head, &mut dyn Shape));

    /// The struct with the fields: `self`, or what an enum over node types
    /// holds. It is what a walk passes, so that [`cast`] finds a type.
    fn inner(&self) -> &dyn Shape;
    fn inner_mut(&mut self) -> &mut dyn Shape;
}

/// One field's value.
#[derive(Clone, Copy)]
pub enum View<'a> {
    Absent,
    Text(&'a str),
    Flag(bool),
    Count(i64),
    Number(&'a Int),
    Float(f64),
    Pos(Pos),
    Trivia(&'a Trivia),
    Dollar(&'a DollarRef),
    Comments(&'a ItemComments),
    /// A record without a header of its own.
    Record(&'a dyn Shape),
    Node(&'a Head, &'a dyn Shape),
    List(&'a dyn List),
}

/// A list of any field type.
pub trait List {
    fn is_empty(&self) -> bool;
    fn each<'a>(&'a self, visit: &mut dyn FnMut(View<'a>));
}

/// A type a node's field can have.
pub trait Field {
    fn view(&self) -> View<'_>;
    fn nodes_mut(&mut self, _visit: &mut dyn FnMut(&mut Head, &mut dyn Shape)) {}
}

macro_rules! leaf_fields {
    ($($ty:ty: $this:ident => $view:expr;)*) => {
        $(impl Field for $ty {
            fn view(&self) -> View<'_> {
                let $this = self;
                $view
            }
        })*
    };
}

leaf_fields! {
    Box<str>: s => View::Text(s);
    bool: b => View::Flag(*b);
    u32: n => View::Count(i64::from(*n));
    char: c => View::Count(i64::from(u32::from(*c)));
    f64: x => View::Float(*x);
    Int: n => View::Number(n);
    Pos: p => View::Pos(*p);
    Trivia: t => View::Trivia(t);
    TriviaKind: k => View::Count(*k as i64);
    DollarRef: d => View::Dollar(d);
    ItemComments: c => View::Comments(c);
}

impl<T: Field> Field for Option<T> {
    fn view(&self) -> View<'_> {
        self.as_ref().map_or(View::Absent, T::view)
    }
    fn nodes_mut(&mut self, visit: &mut dyn FnMut(&mut Head, &mut dyn Shape)) {
        if let Some(x) = self {
            x.nodes_mut(visit);
        }
    }
}

impl<T: Field> Field for Vec<T> {
    fn view(&self) -> View<'_> {
        View::List(self)
    }
    fn nodes_mut(&mut self, visit: &mut dyn FnMut(&mut Head, &mut dyn Shape)) {
        for x in self {
            x.nodes_mut(visit);
        }
    }
}

impl<T: Field> List for Vec<T> {
    fn is_empty(&self) -> bool {
        Vec::is_empty(self)
    }
    fn each<'a>(&'a self, visit: &mut dyn FnMut(View<'a>)) {
        for x in self {
            visit(x.view());
        }
    }
}

/// Calls `enter` with `view`'s node and every node and record below it, a
/// node before what it holds, and passes over what a node holds when `enter`
/// answers false.
pub fn walk<'a>(view: View<'a>, enter: &mut dyn FnMut(Option<&'a Head>, &'a dyn Shape) -> bool) {
    let (head, shape) = match view {
        View::Node(head, shape) => (Some(head), shape),
        View::Record(shape) => (None, shape),
        View::List(list) => return list.each(&mut |x| walk(x, enter)),
        _ => return,
    };
    if enter(head, shape) {
        shape.fields(&mut |_, x| walk(x, enter));
    }
}

/// Calls `change` with the node `head` and `shape` and every node below it.
pub fn walk_mut(
    head: &mut Head,
    shape: &mut dyn Shape,
    change: &mut dyn FnMut(&mut Head, &mut dyn Shape),
) {
    change(head, shape);
    shape.nodes_mut(&mut |head, shape| walk_mut(head, shape, change));
}

/// `shape` as a `T`, when it is one.
pub fn cast<T: Shape>(shape: &dyn Shape) -> Option<&T> {
    (shape as &dyn Any).downcast_ref()
}

/// `shape` as a `T` to change, when it is one.
pub fn cast_mut<T: Shape>(shape: &mut dyn Shape) -> Option<&mut T> {
    (shape as &mut dyn Any).downcast_mut()
}

