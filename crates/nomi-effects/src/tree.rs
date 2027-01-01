//! The calls from each place that a program starts to each effect:
//! `nomi effects --tree`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use nomi_image::FuncId;
use nomi_text::quote::quote;

use crate::crossings::shown;
use crate::edge::Edge;
use crate::lists::{refusal, List, Refusal};
use crate::names::{effect_list, joined};
use crate::program::{Program, Walked};
use crate::reach::is_free;
use crate::refusal::Undetermined;

/// The functions that lead to an effect, and where the walks start. A function
/// is in it once for each walk, however many lead to it, and functions can
/// lead to each other.
#[derive(Default)]
pub(crate) struct Trees {
    roots: Vec<Root>,
    nodes: Vec<Node>,
}

struct Root {
    name: String,
    edge: Edge,
    file: String,
    is_tests: bool,
    /// Whether the body of all that it can run is read.
    is_known: bool,
    node: usize,
}

#[derive(Default)]
struct Node {
    /// Where the function is and its name, which say that those of two walks
    /// are one.
    key: String,
    name: String,
    /// The dependency that declares it.
    package: String,
    calls: Vec<Call>,
    /// The functions that it leads to on the way to an effect, itself or
    /// through std.
    next: Vec<(usize, Edge)>,
    /// How many others it leads to so.
    pure: usize,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Call {
    name: String,
    callee: String,
    edge: Edge,
    /// The list that refuses it.
    refused: Option<String>,
}

/// The list that refuses a call, as a reader names it.
fn refused_by(x: &Refusal) -> String {
    let home = &x.call.home;
    match x.list {
        List::Own => "[effects.self]".to_string(),
        List::Dependencies => "[effects.dependencies]".to_string(),
        List::OwnEntry => format!("the entry for {}", x.entry.as_deref().unwrap_or_default()),
        List::Entry => {
            let entries = if home.through.len() == 1 {
                "entry"
            } else {
                "entries"
            };
            format!("the {entries} for {}", joined(&home.through))
        }
        List::Declared => format!("{}'s own [effects.self]", home.package),
    }
}

/// What makes the nodes of one walk.
struct Maker<'t, 'w, 'i> {
    trees: &'t mut Trees,
    walk: &'w Walked<'i>,
    made: HashMap<FuncId, usize>,
    /// The functions that can reach an effect.
    reaching: HashSet<FuncId>,
    calls: HashMap<FuncId, Vec<Call>>,
    packages: HashMap<String, String>,
}

impl Trees {
    pub fn add(&mut self, program: &Program, walk: &Walked, undetermined: &[Undetermined]) {
        let mut calls: HashMap<FuncId, Vec<Call>> = HashMap::new();
        let mut holders = Vec::new();
        for x in &walk.calls {
            let declared = program.declared(&x.home.package);
            let lists = program.lists();
            let refusal = lists.and_then(|lists| refusal(x, walk.is_tests, lists, declared));
            let call = Call {
                name: x.name.clone(),
                callee: shown(&x.call.callee).to_string(),
                edge: x.call.edge,
                refused: refusal.as_ref().map(refused_by),
            };
            let holder = x.call.holder;
            let of = calls.entry(holder).or_insert_with(|| {
                holders.push(holder);
                Vec::new()
            });
            if !of.contains(&call) {
                of.push(call);
            }
        }
        let mut maker = Maker {
            trees: self,
            walk,
            made: HashMap::new(),
            reaching: walk.from.toward(&holders).into_keys().collect(),
            calls,
            packages: HashMap::new(),
        };
        for (func, edge) in walk.from.walk.starts() {
            let node = maker.node(program, func);
            let from = &walk.from.walk;
            let at = from.declared(func);
            maker.trees.roots.push(Root {
                name: from.name(func).to_string(),
                edge,
                file: program.home(&at.file).file,
                is_tests: walk.is_tests,
                is_known: walk.is_tests || undetermined.iter().all(|x| x.at != at),
                node,
            });
        }
    }
}

impl Maker<'_, '_, '_> {
    fn node(&mut self, program: &Program, func: FuncId) -> usize {
        if let Some(&at) = self.made.get(&func) {
            return at;
        }
        let walk = &self.walk.from.walk;
        let at = walk.declared(func);
        let name = walk.name(func);
        let package = self.packages.entry(at.file.clone());
        let package = package.or_insert_with(|| program.home(&at.file).package);
        let node = self.trees.nodes.len();
        self.trees.nodes.push(Node {
            key: format!("{}:{}:{} {name}", at.file, at.line, at.col),
            name: name.to_string(),
            package: package.clone(),
            calls: self.calls.remove(&func).unwrap_or_default(),
            ..Node::default()
        });
        self.made.insert(func, node);
        // The ways out of it, and out of each function of std on the way, in
        // the order that the walk took them.
        let mut found = Vec::new();
        let mut seen = HashSet::from([func]);
        let mut ways = vec![walk.ways(func).iter()];
        while let Some(last) = ways.last_mut() {
            let Some(way) = last.next() else {
                ways.pop();
                continue;
            };
            if !seen.insert(way.to) {
                continue;
            }
            match (walk.is_std(way.to), self.reaching.contains(&way.to)) {
                (true, true) => ways.push(walk.ways(way.to).iter()),
                (true, false) => {}
                (false, true) => found.push((way.to, way.kind)),
                (false, false) => self.trees.nodes[node].pure += 1,
            }
        }
        for (func, edge) in found {
            let next = self.node(program, func);
            self.trees.nodes[node].next.push((next, edge));
        }
        node
    }
}

fn count(n: usize, one: &str, many: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

fn pure(n: usize) -> String {
    count(n, "function with no effects", "functions with no effects")
}

impl Root {
    fn label(&self) -> String {
        match self.edge {
            Edge::Test => format!("test {}", quote(self.name.as_bytes())),
            edge => noted(&self.name, &[edge.note()]),
        }
    }
}

/// `name` with what is said of it, where there is something.
fn noted(name: &str, notes: &[&str]) -> String {
    let notes: Vec<&str> = notes.iter().copied().filter(|x| !x.is_empty()).collect();
    match notes.is_empty() {
        true => name.to_string(),
        false => format!("{name} ({})", notes.join(", ")),
    }
}

impl Node {
    fn reaches(&self) -> bool {
        !self.calls.is_empty() || !self.next.is_empty()
    }

    /// Its name, whose it is, and how what is above it got to it.
    fn label(&self, edge: Edge) -> String {
        noted(&self.name, &[&self.package, edge.note()])
    }
}

impl Call {
    fn label(&self) -> String {
        noted(&self.callee, &[self.edge.note()])
    }

    /// The effect, and what the lists say of it.
    fn said(&self) -> String {
        match &self.refused {
            Some(list) => format!("{}  refused: {list}", self.name),
            None if is_free(&self.name) => format!("{}  needs no entry", self.name),
            None => self.name.clone(),
        }
    }
}

/// The test cases of each file, the files in the order that they come.
type Cases<'t> = Vec<(&'t str, Vec<&'t Root>)>;

impl Trees {
    /// What is no test, and then the tests.
    fn parts(&self) -> (Vec<&Root>, Cases<'_>) {
        let (tests, roots): (Vec<&Root>, _) = self.roots.iter().partition(|x| x.is_tests);
        let mut files: Cases = Vec::new();
        for root in tests {
            match files.iter_mut().find(|x| x.0 == root.file) {
                Some(of) => of.1.push(root),
                None => files.push((&root.file, vec![root])),
            }
        }
        (roots, files)
    }

    /// The effects of everything below `cases`.
    fn names(&self, cases: &[&Root]) -> BTreeSet<&str> {
        let mut out = BTreeSet::new();
        let mut seen = HashSet::new();
        let mut queue: Vec<usize> = cases.iter().map(|x| x.node).collect();
        while let Some(at) = queue.pop() {
            if seen.insert(at) {
                let node = &self.nodes[at];
                out.extend(node.calls.iter().map(|x| &*x.name));
                queue.extend(node.next.iter().map(|x| x.0));
            }
        }
        out
    }

    /// The trees as lines. The tests of a file are one line, or a tree each
    /// where `has_tests`.
    pub fn text(&self, has_tests: bool) -> String {
        let (roots, files) = self.parts();
        let mut out = Lines {
            trees: self,
            seen: HashSet::new(),
            lines: Vec::new(),
            out: String::new(),
        };
        for root in roots {
            out.root(root);
        }
        for (file, cases) in &files {
            let head = format!("{file}: {}", count(cases.len(), "test", "tests"));
            let reaches = |x: &&&Root| self.nodes[x.node].reaches();
            let reaching = cases.iter().filter(reaches).count();
            if !has_tests {
                let names = Vec::from_iter(self.names(cases));
                let have = if reaching == 1 { "has" } else { "have" };
                out.out += &match reaching {
                    0 => format!("{head}, none of which have effects\n"),
                    n => format!("{head}, {n} of which {have} {}\n", effect_list(&names)),
                };
                continue;
            }
            out.out += &format!("{head}\n");
            for root in cases.iter().filter(reaches) {
                out.root(root);
            }
            let quiet = count(
                cases.len() - reaching,
                "test with no effects",
                "tests with no effects",
            );
            if cases.len() > reaching {
                out.out += &format!("and {quiet}\n");
            }
        }
        if !has_tests && !files.is_empty() {
            out.out += "--tests prints the tree of each test\n";
        }
        out.out
    }

    /// The trees as a Mermaid flowchart.
    pub fn mermaid(&self, has_tests: bool) -> String {
        let (roots, files) = self.parts();
        let mut chart = Chart::new(self);
        for root in roots {
            chart.visit(root.node, root.label());
        }
        for (at, (file, cases)) in files.iter().enumerate() {
            if has_tests {
                for root in cases.iter().filter(|x| self.nodes[x.node].reaches()) {
                    chart.visit(root.node, root.label());
                }
                continue;
            }
            let id = format!("t{}", at + 1);
            let head = format!("{file}: {}", count(cases.len(), "test", "tests"));
            chart.nodes += &format!("  {id}[{}]\n", label(&head));
            for name in self.names(cases) {
                let to = chart.group(name);
                chart.edges += &format!("  {id} --> m{to}\n");
            }
        }
        chart.text()
    }
}

/// The trees of a report as lines. A function is written out once, and is
/// "(above)" after that.
struct Lines<'t> {
    trees: &'t Trees,
    seen: HashSet<&'t str>,
    /// The lines of one tree, each with what is in the column on its right.
    lines: Vec<(String, String)>,
    out: String,
}

impl<'t> Lines<'t> {
    fn root(&mut self, root: &Root) {
        let node = &self.trees.nodes[root.node];
        self.seen.insert(&node.key);
        let label = root.label();
        if node.reaches() {
            self.lines.push((label, String::new()));
            self.below(node, "");
        } else {
            let line = match root.is_known {
                true => format!("{label}: has no effects"),
                false => format!("{label}: its effects are not known"),
            };
            self.lines.push((line, String::new()));
        }
        let width = |x: &str| x.chars().count();
        let right = self.lines.iter().filter(|x| !x.1.is_empty());
        let column = right.map(|x| width(&x.0)).max().unwrap_or(0);
        for (left, right) in self.lines.drain(..) {
            self.out += &left;
            if !right.is_empty() {
                let pad = " ".repeat(column - width(&left) + 3);
                self.out += &format!("{pad}{right}");
            }
            self.out.push('\n');
        }
    }

    fn below(&mut self, node: &'t Node, prefix: &str) {
        let pure_line = usize::from(node.pure > 0);
        let mut left = node.calls.len() + node.next.len() + pure_line;
        let mut next = || {
            left -= 1;
            match left {
                0 => (format!("{prefix}└─ "), format!("{prefix}   ")),
                _ => (format!("{prefix}├─ "), format!("{prefix}│  ")),
            }
        };
        for call in &node.calls {
            let line = next().0 + &call.label();
            self.lines.push((line, call.said()));
        }
        for &step in &node.next {
            let (head, prefix) = next();
            self.chain(step, head, &prefix);
        }
        if node.pure > 0 {
            self.lines
                .push((next().0 + &pure(node.pure), String::new()));
        }
    }

    /// A function, with those after it on the same line for as long as each
    /// leads to one thing.
    fn chain(&mut self, mut step: (usize, Edge), mut line: String, prefix: &str) {
        loop {
            let node = &self.trees.nodes[step.0];
            line += &node.label(step.1);
            if !self.seen.insert(&node.key) {
                self.lines.push((line + " (above)", String::new()));
                return;
            }
            match (&node.calls[..], &node.next[..], node.pure) {
                ([call], [], 0) => {
                    line += &format!(" → {}", call.label());
                    self.lines.push((line, call.said()));
                    return;
                }
                ([], [next], 0) => {
                    line += " → ";
                    step = *next;
                }
                _ => {
                    self.lines.push((line, String::new()));
                    self.below(node, prefix);
                    return;
                }
            }
        }
    }
}

/// A flowchart: a node for each function, and the calls that have an effect
/// in a box for each effect.
struct Chart<'t> {
    trees: &'t Trees,
    nodes: String,
    edges: String,
    /// Which node each function is, by its key.
    ids: HashMap<&'t str, usize>,
    /// The boxes in the order that they were met, each with its calls: which
    /// node each is, and what it says.
    groups: Vec<(&'t str, Vec<(usize, &'t Call)>)>,
    calls: BTreeMap<(&'t str, &'t str, Option<&'t str>), usize>,
    pure: usize,
}

fn label(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "#quot;"))
}

impl<'t> Chart<'t> {
    fn new(trees: &'t Trees) -> Chart<'t> {
        Chart {
            trees,
            nodes: String::new(),
            edges: String::new(),
            ids: HashMap::new(),
            groups: Vec::new(),
            calls: BTreeMap::new(),
            pure: 0,
        }
    }

    /// The box of the effect `name`, from 1.
    fn group(&mut self, name: &'t str) -> usize {
        let at = self.groups.iter().position(|x| x.0 == name);
        let at = at.unwrap_or_else(|| {
            self.groups.push((name, Vec::new()));
            self.groups.len() - 1
        });
        at + 1
    }

    fn call(&mut self, call: &'t Call) -> usize {
        let group = self.group(&call.name) - 1;
        let key = (&*call.name, &*call.callee, call.refused.as_deref());
        let next = self.calls.len() + 1;
        let id = *self.calls.entry(key).or_insert(next);
        if id == next {
            self.groups[group].1.push((id, call));
        }
        id
    }

    fn arrow(&mut self, from: usize, to: &str, edge: Edge) {
        self.edges += &match edge.note() {
            "" => format!("  f{from} --> {to}\n"),
            note => format!("  f{from} -- {} --> {to}\n", label(note)),
        };
    }

    fn visit(&mut self, at: usize, name: String) -> usize {
        let node = &self.trees.nodes[at];
        if let Some(&id) = self.ids.get(&*node.key) {
            return id;
        }
        let id = self.ids.len() + 1;
        self.ids.insert(&node.key, id);
        self.nodes += &format!("  f{id}[{}]\n", label(&name));
        for call in &node.calls {
            let to = format!("c{}", self.call(call));
            self.arrow(id, &to, call.edge);
        }
        for &(next, edge) in &node.next {
            let name = self.trees.nodes[next].label(Edge::Call);
            let to = format!("f{}", self.visit(next, name));
            self.arrow(id, &to, edge);
        }
        if node.pure > 0 {
            self.pure += 1;
            let to = format!("p{}", self.pure);
            self.nodes += &format!("  {to}[{}]\n", label(&pure(node.pure)));
            self.edges += &format!("  f{id} -.-> {to}\n");
        }
        id
    }

    fn text(self) -> String {
        let mut out = format!("flowchart LR\n{}", self.nodes);
        let mut refused = Vec::new();
        for (at, (name, calls)) in self.groups.iter().enumerate() {
            out += &format!("  subgraph m{}[{}]\n", at + 1, label(name));
            for (id, call) in calls {
                let mut text = call.callee.clone();
                if let Some(list) = &call.refused {
                    text += &format!(" (refused: {list})");
                    refused.push(format!("c{id}"));
                }
                out += &format!("    c{id}[{}]\n", label(&text));
            }
            out += "  end\n";
        }
        out += &self.edges;
        if !refused.is_empty() {
            out += "  classDef refused stroke:#d33,stroke-width:2px\n";
            out += &format!("  class {} refused\n", refused.join(","));
        }
        out
    }
}
