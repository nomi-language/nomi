//! Nomi's `Vector`.

use crate::value::{release, Value};
use crate::Shared;

/// How many bits of a position each level of the tree takes.
const BITS: u32 = 5;
const WIDTH: usize = 1 << BITS;

/// An immutable vector: a window onto a tree of shared nodes. Reading an
/// element goes down the tree, and taking a slice costs the same at any
/// length. A change copies the nodes above its element, those that something
/// else holds.
#[derive(Clone, Default)]
pub struct Vector(Shared<Window>);

#[derive(Clone, Default)]
struct Window {
    root: Shared<Node>,
    /// How many branches stand above each leaf.
    height: u32,
    /// How many elements the tree holds.
    held: usize,
    from: usize,
    to: usize,
}

/// Every node but the last of its level holds `WIDTH` of what it holds.
#[derive(Clone)]
enum Node {
    Leaf(Vec<Value>),
    Branch(Vec<Shared<Node>>),
}

impl Default for Node {
    fn default() -> Node {
        Node::Leaf(Vec::new())
    }
}

impl Node {
    fn empty(height: u32) -> Node {
        match height {
            0 => Node::default(),
            _ => Node::Branch(Vec::new()),
        }
    }

    /// Puts `item` after the last element, `at`, of a node with room for it.
    fn append(&mut self, height: u32, at: usize, item: Value) {
        match self {
            Node::Leaf(items) => items.push(item),
            Node::Branch(nodes) => {
                let below = height.saturating_sub(1);
                if digit(at, height) == nodes.len() {
                    nodes.push(Shared::new(Node::empty(below)));
                }
                if let Some(last) = nodes.last_mut() {
                    Shared::make_mut(last).append(below, at, item);
                }
            }
        }
    }

    fn get_mut(&mut self, height: u32, at: usize) -> Option<&mut Value> {
        match self {
            Node::Leaf(items) => items.get_mut(digit(at, 0)),
            Node::Branch(nodes) => {
                let node = nodes.get_mut(digit(at, height))?;
                Shared::make_mut(node).get_mut(height.saturating_sub(1), at)
            }
        }
    }

    /// Takes out the elements that nothing outside the node holds. The tree
    /// is a few levels high at most.
    fn take(&mut self, out: &mut Vec<Value>) {
        match self {
            Node::Leaf(items) => out.append(items),
            Node::Branch(nodes) => {
                for node in std::mem::take(nodes) {
                    if let Some(mut node) = Shared::into_inner(node) {
                        node.take(out);
                    }
                }
            }
        }
    }
}

/// Which part of a node of this height holds the element at `at`.
fn digit(at: usize, height: u32) -> usize {
    (at >> (BITS * height)) % WIDTH
}

impl FromIterator<Value> for Vector {
    fn from_iter<I: IntoIterator<Item = Value>>(items: I) -> Vector {
        items.into_iter().fold(Vector::default(), Vector::push)
    }
}

impl From<Vec<Value>> for Vector {
    fn from(items: Vec<Value>) -> Vector {
        match items.len() {
            0..=WIDTH => Vector(Shared::new(Window {
                height: 0,
                held: items.len(),
                from: 0,
                to: items.len(),
                root: Shared::new(Node::Leaf(items)),
            })),
            _ => items.into_iter().collect(),
        }
    }
}

impl Vector {
    pub fn len(&self) -> usize {
        self.0.to - self.0.from
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<&Value> {
        let at = self.position(index)?;
        let (mut node, mut height) = (&*self.0.root, self.0.height);
        loop {
            match node {
                Node::Leaf(items) => return items.get(digit(at, 0)),
                Node::Branch(nodes) => node = nodes.get(digit(at, height))?,
            }
            height = height.saturating_sub(1);
        }
    }

    /// The element at `index`, for what does not look there again: it is moved
    /// out when nothing else holds it.
    pub(crate) fn take(&mut self, index: usize) -> Option<Value> {
        let item = self.get(index)?;
        if item.is_plain() {
            return Some(item.another());
        }
        match self.own(index) {
            Some(item) => Some(std::mem::take(item)),
            None => self.get(index).cloned(),
        }
    }

    /// The element at `index`, when nothing else holds it or what it is in.
    fn own(&mut self, index: usize) -> Option<&mut Value> {
        let at = self.position(index)?;
        let window = Shared::get_mut(&mut self.0)?;
        let mut node = Shared::get_mut(&mut window.root)?;
        let mut height = window.height;
        loop {
            match node {
                Node::Leaf(items) => return items.get_mut(digit(at, 0)),
                Node::Branch(nodes) => {
                    node = Shared::get_mut(nodes.get_mut(digit(at, height))?)?;
                }
            }
            height = height.saturating_sub(1);
        }
    }

    /// Where the tree holds the element at `index`.
    fn position(&self, index: usize) -> Option<usize> {
        (index < self.len()).then(|| self.0.from + index)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Value> {
        (0..self.len()).filter_map(|i| self.get(i))
    }

    /// The elements from position `from` up to `to`, shared. A position past
    /// the end is the end.
    pub fn slice(&self, from: usize, to: usize) -> Vector {
        let to = to.min(self.len());
        Vector(Shared::new(Window {
            root: self.0.root.clone(),
            from: self.0.from + from.min(to),
            to: self.0.from + to,
            ..*self.0
        }))
    }

    /// This vector with `item` after its last.
    pub fn push(mut self, item: Value) -> Vector {
        if self.0.from > 0 && self.0.from >= self.len() {
            // A queue leaves behind more than it holds.
            self = self.iter().cloned().collect();
        }
        let window = Shared::make_mut(&mut self.0);
        if window.to < window.held {
            // The tree goes on past the window.
            let root = Shared::make_mut(&mut window.root);
            if let Some(next) = root.get_mut(window.height, window.to) {
                *next = item;
            }
        } else {
            if window.held == WIDTH << (BITS * window.height) {
                let full = std::mem::take(&mut window.root);
                window.root = Shared::new(Node::Branch(vec![full]));
                window.height += 1;
            }
            let root = Shared::make_mut(&mut window.root);
            root.append(window.height, window.held, item);
            window.held += 1;
        }
        window.to += 1;
        self
    }

    /// This vector with another element at `index`, or `None` when it has no
    /// such position.
    pub fn with(mut self, index: usize, item: Value) -> Option<Vector> {
        let at = self.position(index)?;
        let window = Shared::make_mut(&mut self.0);
        *Shared::make_mut(&mut window.root).get_mut(window.height, at)? = item;
        Some(self)
    }

    /// This vector, then `other`.
    pub fn concat(self, other: &Vector) -> Vector {
        match self.is_empty() {
            true => other.clone(),
            false => other.iter().cloned().fold(self, Vector::push),
        }
    }

    pub(crate) fn is_last_holder(&self) -> bool {
        let window = &*self.0;
        Shared::strong_count(&self.0) == 1
            && Shared::strong_count(&window.root) == 1
            && window.held > 0
    }

    /// The elements that nothing else holds, those outside the window too.
    pub(crate) fn into_last_items(self) -> Option<Vec<Value>> {
        let mut root = Shared::into_inner(Shared::into_inner(self.0)?.root)?;
        let mut items = Vec::new();
        root.take(&mut items);
        Some(items)
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        if let Node::Leaf(items) = self {
            if items.iter().any(Value::owns_more) {
                release(std::mem::take(items));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vector(items: &[i64]) -> Vector {
        let items: Vec<Value> = items.iter().map(|&n| Value::Int(n.into())).collect();
        items.into()
    }

    fn show(xs: &Vector) -> String {
        format!("{:?}", xs.iter().collect::<Vec<_>>())
    }

    #[test]
    fn a_change_leaves_every_other_holder_alone() {
        let xs = vector(&[1, 2, 3, 4]);
        let middle = xs.slice(1, 3);
        let nine = || Value::Int(9i64.into());
        assert_eq!(show(&middle), "[2, 3]");
        assert_eq!(show(&middle.clone().push(nine())), "[2, 3, 9]");
        assert_eq!(show(&middle.clone().concat(&xs)), "[2, 3, 1, 2, 3, 4]");
        let changed = middle.clone().with(1, nine());
        assert_eq!(changed.as_ref().map(show).as_deref(), Some("[2, 9]"));
        assert!(middle.clone().with(2, nine()).is_none());
        assert_eq!(
            (show(&xs), show(&middle)),
            ("[1, 2, 3, 4]".into(), "[2, 3]".into())
        );
    }

    /// An element that is taken is gone from a vector that nothing else holds,
    /// and stays in every other, whatever the height of its tree.
    #[test]
    fn an_element_is_taken_from_the_last_holder_alone() {
        let text = |n: usize| Value::string(format!("text {n}"));
        for len in [3, 40, 1100] {
            let at = len - 1;
            let want = format!("{:?}", text(at));
            let mut own: Vector = (0..len).map(text).collect();
            let other = own.clone();
            assert_eq!(format!("{:?}", own.take(at).unwrap()), want);
            assert_eq!(format!("{:?}", own.get(at).unwrap()), want);
            drop(other);
            // A slice shares the tree and not the window.
            let slice = own.slice(0, len);
            assert_eq!(format!("{:?}", own.take(at).unwrap()), want);
            assert_eq!(format!("{:?}", slice.get(at).unwrap()), want);
            drop(slice);
            assert_eq!(format!("{:?}", own.take(at).unwrap()), want);
            assert!(matches!(own.get(at), Some(Value::Unit)));
            assert!(own.take(len).is_none());
        }
    }

    #[test]
    fn a_slice_stops_at_the_end() {
        let xs = vector(&[1, 2, 3]);
        assert_eq!(show(&xs.slice(2, 9)), "[3]");
        assert_eq!(show(&xs.slice(7, 9)), "[]");
        assert_eq!(show(&xs.slice(1, 3).slice(1, 2)), "[3]");
        assert!(xs.slice(1, 1).is_empty() && Vector::default().is_empty());
        assert!(xs.slice(0, 2).get(2).is_none());
    }

    #[test]
    fn a_tree_of_any_height_holds_its_elements_in_order() {
        let int = |n: usize| Value::Int((n as i64).into());
        let shown = |xs: &Vector| xs.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>();
        for len in [0, 1, 31, 32, 33, 1023, 1024, 1025, 32_768, 32_769, 40_000] {
            let all: Vec<Value> = (0..len).map(int).collect();
            let want: Vec<String> = (0..len).map(|n| n.to_string()).collect();
            let xs = Vector::from(all);
            assert_eq!((xs.len(), shown(&xs)), (len, want));
            assert!(xs.get(len).is_none());
        }
        let xs: Vector = (0..2000).map(int).collect();
        for at in [0, 31, 32, 1023, 1024, 1999] {
            let changed = xs.clone().with(at, Value::Unit).unwrap();
            let differs = |i: &usize| shown(&changed)[*i] != shown(&xs)[*i];
            assert_eq!(
                (0..2000).step_by(97).filter(differs).count(),
                usize::from(at == 0)
            );
            assert!(matches!(changed.get(at), Some(Value::Unit)));
        }
        // A push onto a slice leaves the elements past it to the others.
        let start = xs.slice(0, 1000).push(Value::Unit);
        assert_eq!(start.len(), 1001);
        assert_eq!(format!("{:?}", xs.get(1000)), "Some(1000)");
        let both = xs.slice(1990, 2000).concat(&xs.slice(0, 40));
        let want: Vec<String> = (1990..2000).chain(0..40).map(|n| n.to_string()).collect();
        assert_eq!(shown(&both), want);
    }

    /// Nodes on the way to one element are all that a change copies.
    #[test]
    fn a_change_shares_every_node_but_those_above_it() {
        let int = |n: usize| Value::Int((n as i64).into());
        let xs: Vector = (0..32_768).map(int).collect();
        let changed = xs.clone().with(5, Value::Unit).unwrap();
        let nodes = |xs: &Vector| {
            let (mut all, mut pending) = (Vec::new(), vec![xs.0.root.clone()]);
            while let Some(node) = pending.pop() {
                if let Node::Branch(nodes) = &*node {
                    pending.extend(nodes.iter().cloned());
                }
                all.push(Shared::as_ptr(&node));
            }
            all
        };
        let (before, after) = (nodes(&xs), nodes(&changed));
        assert_eq!(before.len(), 1 + 32 + 1024);
        assert_eq!(
            after.iter().filter(|node| !before.contains(node)).count(),
            3
        );
    }

    #[test]
    fn a_deep_vector_is_freed_without_deep_calls() {
        let mut value = Value::Unit;
        for _ in 0..1_000_000 {
            value = Value::Vector(vec![value].into());
        }
        drop(value);
    }
}
