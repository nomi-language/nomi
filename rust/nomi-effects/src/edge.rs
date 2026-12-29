//! How the walk gets from one function to the next, and the words that say so.

/// Why a function counts as reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    /// The walk starts from it: `main`, or a public function.
    Root,
    /// The walk starts from it, a test case.
    Test,
    /// A boot, what shows its failure, or what makes a test group's `Startup`.
    Boot,
    Call,
    /// It is used as a value, which counts whether or not it is called.
    Value,
    /// It implements the interface function that a call names.
    Dispatch,
    /// It shows a type that a displayed value may be or hold.
    Display,
    /// It inspects a type that a rendering or a failed test's report names.
    Debug,
    /// It compares or hashes a type that a compared or hashed value may be or
    /// hold.
    Keys,
    /// It computes a `once` that is read.
    Once,
}

impl Edge {
    pub const ALL: [Edge; 10] = [
        Edge::Root,
        Edge::Test,
        Edge::Boot,
        Edge::Call,
        Edge::Value,
        Edge::Dispatch,
        Edge::Display,
        Edge::Debug,
        Edge::Keys,
        Edge::Once,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Edge::Root => "root",
            Edge::Test => "test",
            Edge::Boot => "boot",
            Edge::Call => "call",
            Edge::Value => "value",
            Edge::Dispatch => "dispatch",
            Edge::Display => "display",
            Edge::Debug => "debug",
            Edge::Keys => "keys",
            Edge::Once => "once",
        }
    }

    /// What a tree writes after a function that it reached so, if anything.
    pub(crate) fn note(self) -> &'static str {
        match self {
            Edge::Value => "as a value",
            Edge::Dispatch => "through an interface",
            Edge::Display => "displays a value",
            Edge::Debug => "inspects a value",
            Edge::Keys => "compares or hashes a value",
            Edge::Once => "a once's initializer",
            Edge::Boot => "a boot",
            Edge::Root | Edge::Test | Edge::Call => "",
        }
    }
}

/// One function on the way from a root to a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub func: String,
    pub edge: Edge,
    /// The type and the function it implements, when it is in an impl.
    pub imp: Option<(String, String)>,
}

/// How a program reaches a call through `chain`, whose last function holds it
/// and gets to `callee` by `edge`.
pub fn reach_text(chain: &[Step], edge: Edge, callee: &str) -> String {
    let Some(first) = chain.first() else {
        return String::new();
    };
    let mut out = format!("reached from {}", root(first));
    for pair in chain.windows(2) {
        out.push_str("; ");
        out.push_str(&step_text(&pair[0].func, &pair[1]));
    }
    if let (Edge::Value, Some(last)) = (edge, chain.last()) {
        let last = &last.func;
        out.push_str(&format!(
            "; `{last}` uses `{callee}` as a value here, which counts whether or not it is called"
        ));
    }
    out
}

fn root(step: &Step) -> String {
    let name = &step.func;
    match step.edge {
        Edge::Test => format!("test {}", quoted(name)),
        Edge::Boot => format!("the boot `{name}`"),
        _ => format!("`{name}`"),
    }
}

/// How the walk got from `from` to `step`.
pub(crate) fn step_text(from: &str, step: &Step) -> String {
    let name = &step.func;
    let (ty, method) = match &step.imp {
        Some((ty, func)) if !func.is_empty() => (ty, func),
        _ => (name, name),
    };
    match step.edge {
        Edge::Call => format!("`{from}` calls `{name}`"),
        Edge::Value if name == "lambda" => {
            format!("`{from}` makes a lambda, which counts whether or not it is called")
        }
        Edge::Value => {
            format!("`{from}` uses `{name}` as a value, which counts whether or not it is called")
        }
        Edge::Dispatch => format!("`{from}` calls `{method}` through an interface, and any implementation of it counts, including `{name}`"),
        Edge::Display => format!("`{from}` displays a value that may be or hold a `{ty}`, so `impl Display for {ty}` counts"),
        Edge::Debug => format!("`{from}` inspects a value that may be or hold a `{ty}`, so `impl Debug for {ty}` counts"),
        Edge::Keys => format!("`{from}` compares or hashes a value that may be or hold the type `{name}` is for, so it counts"),
        Edge::Once => format!("`{from}` reads `{name}`, so its initializer counts"),
        Edge::Boot => format!("the boot `{name}` runs first"),
        Edge::Root | Edge::Test => format!("`{from}` reaches `{name}`"),
    }
}

/// `text` as Go's `%q` writes it.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\u{b}' => out.push_str("\\v"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
