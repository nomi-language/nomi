//! Holds what the checker decides about bodies to Go's elaboration.
//!
//! Go's rows are in each program's `elaboration.jsonl`, one for each entry of
//! a table of its file analysis. Both sides are written as one line of text
//! for each entry, by its table and its node, and the lines are compared.
//!
//! What Go repeats is left out of a line: the symbol and the file of a
//! callee, its names in std and the type that qualifies it all follow from
//! its declaration. The call Go writes of a subtype's `option_from` for a
//! literal is left out too: the literal's own entry names the function.
//!
//! Go's place of an argument has the type its parameter is declared with, `T`
//! where the crate has what `T` is in the call, so a type parameter in one
//! stands for any type in the other.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use nomi_check::arena::{DeclId, FileId, ImplId, ParamId, TypeId};
use nomi_check::elaborate::{
    Call, Display, Enters, Fill, Form, Held, Pattern, Place, Reach, Table, Tagged, Through, Walk,
    Walks, Within,
};
use nomi_check::known::Item;
use nomi_check::made::Made;
use nomi_check::program::{DeclKind, Meaning, Program, Shape};
use nomi_check::source::Sources;
use nomi_check::types::TypeKind;
use nomi_syntax::ast::{self, Node, NodeId, NodeKind};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use super::bodies::{keys, listed};
use super::json::Json;
use super::rows::Writer;

/// The call that each argument is the only one of.
type OnlyIn = BTreeMap<String, String>;

/// What each entry says, by its table and its node.
type Lines = BTreeMap<(&'static str, String), String>;

/// What the crate records of some files.
#[derive(Default)]
struct Recorded {
    lines: Lines,
    /// The entries that say what others do, which Go leaves out in places:
    /// * the place of a value that asks for the type the value has;
    /// * how a spread is walked, which its type says;
    /// * the type arguments of a call that builds a value, which are its
    ///   type's;
    /// * the struct that a literal builds, which is its type;
    /// * the type before the parts of a literal of a collection, `Set` in
    ///   `Set[1]`, and of a pattern;
    /// * how the rows of a group are walked, which their type says;
    /// * that the value of a `type` over a type with a rule keeps the rule,
    ///   at each call of `Smallest(Smaller(3))`: Go says it at one of them.
    implied: HashSet<(&'static str, String)>,
    calls: OnlyIn,
    /// The keys of the nodes that a file has as it is written, and where a
    /// declaration starts, for `Sites`.
    written: HashSet<String>,
    starts: HashSet<String>,
    /// The type of each value, and whether it has none because it leaves.
    values: HashMap<String, (String, bool)>,
    /// What each `try` is over. Go asks for a `Result<T, Int>` there, whatever
    /// the error is and of an `Option` too, so only the `T` is compared.
    tries: HashSet<String>,
    /// The type before the parts of a pattern, which is the pattern's.
    heads: BTreeMap<String, Vec<String>>,
}

pub type Keys = HashMap<FileId, HashMap<NodeId, String>>;

pub fn all_keys(writer: &Writer<'_>) -> Keys {
    let files = writer.sources.ids();
    files.map(|x| (x, keys(writer, x))).collect()
}

/// The tables that are compared.
const TABLES: &[&str] = &[
    "AppReads",
    "BindingFallbacks",
    "BlockDebug",
    "Calls",
    "CallDefaults",
    "Coercions",
    "Conversions",
    "DefaultedRefs",
    "ExpectedTypes",
    "GroupRowTypes",
    "HoleDisplays",
    "ImplFuncTypeParams",
    "InferredTypeParamBounds",
    "IrrefutablePatterns",
    "IterViews",
    "Operators",
    "OwnTypeSpreads",
    "PatternTypes",
    "PatternVariants",
    "Sites",
    "SubtestsRowTypes",
    "SubtypeLiterals",
    "SubtypePatterns",
    "SubtypeRuleChecks",
    "TargetStructs",
    "TupleItems",
    "TypeExprTypes",
    "TypedLiterals",
    "UnwrapFailures",
];

fn go_slots(slots: &[Json]) -> String {
    let slots = slots.iter().map(|x| match x.text("Fill") {
        "SlotArg" => match x.text("Arg") {
            "" => "0".to_string(),
            at => at.to_string(),
        },
        "SlotPiped" => "|".to_string(),
        "SlotDefault" => "=".to_string(),
        _ => "-".to_string(),
    });
    slots.collect::<Vec<_>>().join(" ")
}

fn go_display(x: &Json) -> String {
    let form = x.text("Form").trim_start_matches("Display");
    let parts: Vec<String> = x.items("Parts").iter().map(go_display).collect();
    format!(
        "{form} {} {} [{}]",
        x.text("Type"),
        x.text("Method"),
        parts.join(", ")
    )
}

fn go_held(x: &Json) -> String {
    let of = |x: &Json| match x.own_text() {
        "" | "null" => "?".to_string(),
        x => x.to_string(),
    };
    let (into, by) = match x.get("Conj") {
        Some(all) => (all.own_text(), x.items("Impls").iter().map(of).collect()),
        None => {
            let by = x.get("Impl").map_or("?".to_string(), of);
            (x.text("Iface"), vec![by])
        }
    };
    format!("{} into {into} by {}", x.text("Value"), by.join(", "))
}

/// What a row of Go's says.
fn go_line(table: &str, x: &Json) -> String {
    match table {
        "Calls" => {
            let of = x.get("Callee").expect("a callee");
            let kind = of.text("Kind").trim_start_matches("Callee");
            let mut decl = of.text("Decl").to_string();
            if kind == "Variant" {
                decl = format!("{decl}.{}", of.get("Ref").map_or("", |x| x.text("name")));
            }
            let form = of.text("Form").trim_start_matches("Operator");
            let (block, receiver) = (of.text("Impl"), of.text("For"));
            let slots = go_slots(x.items("Slots"));
            format!("{kind} {decl} ({form} {block} {receiver}) {slots}")
        }
        "AppReads" => {
            let field = x.get("Field").expect("a field");
            let (name, ty) = (field.text("Name"), field.text("Type"));
            format!("{}.{name}: {ty}", x.text("App"))
        }
        "SubtypeLiterals" => {
            let of = x.items("Steps").iter().map(|x| x.text("Type"));
            format!(
                "{} by {}",
                x.text("Type"),
                of.collect::<Vec<_>>().join(", ")
            )
        }
        "TypedLiterals" => {
            let failure = x.get("Failure").map_or(String::new(), go_display);
            let tag = x.text("Tag").split('<').next().unwrap_or_default();
            let parts = [x.text("Interface"), tag, x.text("Slot"), &failure];
            parts.join(" ")
        }
        "Sites" => go_site(x),
        "CallDefaults" | "DefaultedRefs" => {
            let slots = x.items("Slots").iter().zip(x.items("From"));
            let slots = slots.map(|(slot, of)| format!("{} {}", slot.own_text(), of.own_text()));
            slots.collect::<Vec<_>>().join(", ")
        }
        "Operators" => {
            let form = x.text("Form").trim_start_matches("Operator");
            match x.get("Impl") {
                Some(of) => {
                    let args = of.items("Args").iter().map(Json::own_text);
                    let args: Vec<&str> = args.collect();
                    format!(
                        "{form} {}<{}> {} {}",
                        of.text("Interface"),
                        args.join(", "),
                        of.text("Receiver"),
                        of.text("Method")
                    )
                }
                None => format!("{form} {}", x.text("Bound")).trim_end().to_string(),
            }
        }
        "HoleDisplays" | "UnwrapFailures" => go_display(x),
        "Coercions" => go_held(x),
        "Conversions" => {
            let parts: Vec<String> = x.items("Boxes").iter().map(go_held).collect();
            parts.join("; ")
        }
        "IterViews" => format!(
            "{} of {} by {} {}",
            x.text("Source"),
            x.text("Elem"),
            x.text("Domain").trim_start_matches("IterView"),
            x.text("Impl")
        ),
        "ImplFuncTypeParams" => {
            let Json::Object(of) = x else {
                return String::new();
            };
            let of = of.iter().map(|x| format!("{}={}", x.0, x.1.own_text()));
            let mut of: Vec<String> = of.collect();
            of.sort_unstable();
            of.join("; ")
        }
        "SubtypePatterns" => format!("{} {}", x.text("Subtype"), x.text("Tests") == "true"),
        "SubtypeRuleChecks" => {
            let of = x.items("Tries").iter().map(|x| x.text("Arg"));
            of.collect::<Vec<_>>().join(", ")
        }
        "InferredTypeParamBounds" => {
            let Json::Object(of) = x else {
                return String::new();
            };
            let mut of: Vec<&str> = of.iter().map(|x| &*x.0).collect();
            of.sort_unstable();
            of.join(", ")
        }
        "BlockDebug" => "made".to_string(),
        _ => x.own_text().to_string(),
    }
}

/// What Go says at a name, a `try`, a `must` or an assertion, but for what
/// follows from the declaration that the name stands for.
fn go_site(x: &Json) -> String {
    let mut out = Vec::new();
    if let Some(Json::Object(of)) = x.get("CallTypeArgs") {
        let mut args: Vec<String> = of
            .iter()
            .map(|(name, ty)| format!("{name}={}", ty.own_text()))
            .collect();
        args.sort_unstable();
        out.append(&mut args);
    }
    for name in ["DispatchImpl", "CallInterface"] {
        if let Some(of) = x.get(name) {
            out.push(format!("{name} {}", of.own_text()));
        }
    }
    // A `must` says what it fails with in `UnwrapFailures`.
    if let Some(x) = x.get("TryOp") {
        let ty = x.text("InputTy");
        out.push(match x.get("Bang") {
            Some(_) => format!("must {ty}"),
            None => format!("try {ty} in {}", x.text("Boundary")),
        });
    }
    if let Some(x) = x.get("Assertion") {
        let parts = ["Keyword", "InputTy", "Boundary"].map(|name| x.text(name));
        out.push(parts.join(" "));
    }
    out.join("; ")
}

fn expected(path: &Path) -> Lines {
    let mut out = Lines::new();
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    for row in text.lines() {
        let table = row
            .strip_prefix("{\"table\":\"")
            .and_then(|x| x.split('"').next());
        let Some(table) = TABLES.iter().find(|x| Some(**x) == table) else {
            continue;
        };
        let row = Json::read(row);
        // The calls that Go writes to check a rule. `SubtypeLiterals` and
        // `SubtypeRuleChecks` say what each is for.
        let at = row.text("at");
        if at.contains(".SubtypeLiterals") || at.contains(".SubtypeRuleChecks") {
            continue;
        }
        let value = row.get("value").expect("a value");
        let mut at = row.text("at");
        if *table == "Sites" {
            let node = at.rfind(".nomi:").unwrap_or(0);
            at = at[node..].find('-').map_or(at, |x| &at[..node + x]);
        }
        // A string that its place reads as a literal of a type has the tag
        // that it is without.
        at = at.trim_end_matches(".TargetLiterals:TaggedString");
        // A `todo` that is a value is an `Ident` to Go's parser.
        at = at.trim_end_matches(".TodoPlaceholders:Todo");
        // The call that an `in` is.
        at = at.trim_end_matches(".Memberships:Call");
        let line = go_line(table, value);
        let empty = line.trim().is_empty();
        if !(empty && matches!(*table, "Sites" | "TypedLiterals")) {
            out.insert((table, at.to_string()), line);
        }
    }
    // The place of a literal that a rule is checked for is the rule's type.
    for (key, line) in out.clone() {
        let place = ("ExpectedTypes", key.1);
        if let ("SubtypeLiterals", Some(ty)) = (key.0, out.get_mut(&place)) {
            *ty = line.split(" by ").next().unwrap_or_default().to_string();
        }
    }
    out
}

/// Writes the crate's records as Go's are written.
struct Records<'w, 'a> {
    writer: &'w Writer<'a>,
    /// The keys of std's nodes, and of the program's own.
    keys: [&'w Keys; 2],
    syntax: &'w Syntax,
}

/// What the comparison reads of a program's syntax.
#[derive(Default)]
struct Syntax {
    /// What a pattern has before its parts, by the pattern.
    heads: HashMap<(FileId, NodeId), NodeId>,
    /// Where each name, `try` and assertion is, and what a call names.
    sites: HashMap<(FileId, NodeId), Pos>,
    /// The table of a `subtests`.
    rows: HashMap<(FileId, NodeId), NodeId>,
    /// The name of a test, or of what a test is written above.
    tests: HashMap<(FileId, NodeId), String>,
    /// The call that each argument is the only one of, by their keys.
    calls: HashMap<(FileId, NodeId), NodeId>,
    /// The literal that each name with an owner or a module is the head of,
    /// and the names' keys inside the literal's.
    built: HashMap<(FileId, NodeId), (NodeId, &'static str)>,
    /// What each `try` is over.
    tries: HashSet<(FileId, NodeId)>,
    /// What a literal of a collection has before its parts, and what the
    /// `where` of a `derive` asks.
    lists: HashSet<(FileId, NodeId)>,
    /// The function that each `tap f` names.
    taps: HashMap<(FileId, NodeId), NodeId>,
}

fn site_of(node: &Node) -> Pos {
    match &node.kind {
        NodeKind::FieldAccess(x) => x.field.head.pos,
        NodeKind::DotVariant(_) => node.head.pos.right(1),
        _ => node.head.pos,
    }
}

fn syntax(writer: &Writer<'_>) -> Syntax {
    let mut out = Syntax::default();
    for file in writer.sources.ids() {
        if writer.names.is_empty() == writer.names.contains_key(&file) {
            continue;
        }
        for node in &writer.sources[file].tree {
            walk(node.view(), &mut |head, shape| {
                if let Some(head) = head {
                    let mut site = head.pos;
                    // Go writes the call that an `in` is after the operator.
                    if cast::<ast::Binary>(shape).is_some_and(|x| x.op.0 == "in") {
                        site.col += 1;
                    }
                    if let Some(x) = cast::<ast::Call>(shape) {
                        site = site_of(&x.func);
                        if let [only] = &x.args[..] {
                            out.calls.insert((file, only.head.id), head.id);
                        }
                    }
                    if let Some(x) = cast::<ast::FieldAccess>(shape) {
                        site = x.field.head.pos;
                    }
                    if let Some(x) = cast::<ast::TaggedString>(shape) {
                        site.col -= x.tag.len() as u32;
                    }
                    if let Some(name) = cast::<ast::Tap>(shape).and_then(|x| x.name.as_ref()) {
                        out.taps.insert((file, head.id), name.head.id);
                    }
                    let rows = cast::<ast::Subtests>(shape).and_then(|x| x.rows.as_ref());
                    let rows = rows.or_else(|| Some(&cast::<ast::GroupSubtests>(shape)?.rows));
                    if let Some(rows) = rows {
                        out.rows.insert((file, head.id), rows.head.id);
                    }
                    if let Some(x) = cast::<ast::TestDecl>(shape) {
                        let mut name = x.name.to_string();
                        for (c, written) in [
                            ('\\', "\\\\"),
                            ('"', "\\\""),
                            ('\n', "\\n"),
                            ('\r', "\\r"),
                            ('\t', "\\t"),
                        ] {
                            name = name.replace(c, written);
                        }
                        out.tests.insert((file, head.id), name);
                    }
                    out.sites.insert((file, head.id), site);
                }
                let named = cast::<ast::EnumPattern>(shape).map(|x| &*x.variant);
                let named = named
                    .or_else(|| cast::<ast::StructPattern>(shape)?.type_name.as_deref())
                    .or_else(|| cast::<ast::ListPattern>(shape)?.type_name.as_deref())
                    .or_else(|| cast::<ast::MapPattern>(shape)?.type_name.as_deref());
                if let (Some(head), Some(named)) = (head, named) {
                    out.heads.insert((file, head.id), named.head.id);
                }
                if let Some(x) = cast::<ast::TryOp>(shape).and_then(|x| x.expr.as_ref()) {
                    out.tries.insert((file, x.head.id));
                }
                let list = cast::<ast::ListLit>(shape).and_then(|x| x.type_name.as_deref());
                let list = list.or_else(|| cast::<ast::MapLit>(shape)?.type_name.as_deref());
                if let Some(x) = list {
                    out.lists.insert((file, x.head.id));
                    if let ast::TypeKind::QualifiedType(x) = &x.kind {
                        out.lists.insert((file, x.member.head.id));
                    }
                }
                if let Some(x) = cast::<ast::ImplConformance>(shape) {
                    let asked = x.where_clauses.iter().flat_map(|x| &x.bounds);
                    out.lists.extend(asked.map(|x| (file, x.head.id)));
                }
                let built = cast::<ast::StructLit>(shape).and_then(|x| x.type_name.as_deref());
                // `Kvs{}` of a type over a map.
                out.lists.extend(built.map(|x| (file, x.head.id)));
                if let (Some(head), Some(ast::TypeKind::QualifiedType(x))) =
                    (head, built.map(|x| &x.kind))
                {
                    let id = built.map_or(head.id, |x| x.head.id);
                    out.built.insert((file, id), (head.id, "/0:QualifiedType"));
                    let member = (head.id, "/0/0:SimpleType");
                    out.built.insert((file, x.member.head.id), member);
                }
                true
            });
        }
    }
    out
}

impl Records<'_, '_> {
    fn key(&self, file: FileId, node: NodeId) -> Option<&str> {
        let of = self.keys.iter().find_map(|x| x.get(&file));
        of?.get(&node).map(String::as_str)
    }

    /// The key of what is at `path` in a node, where the two start at one
    /// place.
    fn inside(&self, file: FileId, node: NodeId, path: &str) -> String {
        let whole = self.key(file, node).unwrap_or_default();
        let whole = match whole.rsplit_once(':') {
            // One that is itself inside a node that starts where it does.
            Some((of, _)) if of.rsplit(':').next().is_some_and(|x| x.contains('/')) => of,
            _ => whole,
        };
        format!("{whole}{path}")
    }

    fn decl(&self, decl: DeclId) -> String {
        let program = self.writer.program;
        let of = &program.decls[decl];
        if let (DeclKind::Variant, Some(parent)) = (of.kind, of.parent) {
            return format!("{}.{}", self.decl(parent), program.text(of.name));
        }
        if let Some(key) = of.node.and_then(|x| self.key(of.file, x)) {
            // Go makes a function of a `phrase`, and a `once` of the others.
            let made = match of.kind {
                DeclKind::Function => ":FuncDef",
                _ => ":OnceBinding",
            };
            return key.replace(":KeywordDecl", made);
        }
        match of.holder {
            Some(block) => self.in_body(block, self.writer.function_key(block, decl)),
            None => self.member(decl).unwrap_or_default(),
        }
    }

    /// An interface's function, which is no node of its own to `keys`.
    fn member(&self, decl: DeclId) -> Option<String> {
        let of = &self.writer.program.decls[decl];
        let tree = &self.writer.sources[of.file].tree;
        let mut found = tree.iter().filter_map(|x| match &x.kind {
            NodeKind::InterfaceDef(x) => x.methods.iter().find(|x| Some(x.head.id) == of.node),
            _ => None,
        });
        let span = found.next()?.head.span;
        let name = self.writer.file_name(of.file);
        let start = self.writer.offset(of.file, span.start)?;
        let end = self.writer.offset(of.file, span.end)?;
        Some(format!("{name}:{start}-{end}:InterfaceMethod"))
    }

    fn block(&self, id: ImplId) -> String {
        let key = self.writer.block_key(id, &self.writer.program.impls[id]);
        self.in_body(id, key)
    }

    /// The `key` of an impl or of its function, which Go puts under the type
    /// when it is the `Debug` of one that a body declares.
    fn in_body(&self, id: ImplId, key: String) -> String {
        let program = self.writer.program;
        let ty = program.impls[id].receiver.map(|x| &program.decls[x]);
        let within = ty.filter(|x| x.scope != program.files[x.file].scope);
        let ty = within.and_then(|x| self.key(x.file, x.node?));
        match ty.filter(|_| program.made.get(&id) == Some(&Made::Name)) {
            Some(ty) => {
                let at = key.rfind(['/', ':']).unwrap_or(key.len());
                let at = key[..at].rfind('/').filter(|_| key.ends_with(":FuncDef"));
                let at = at.or_else(|| key.rfind(['/', ':'])).unwrap_or(key.len());
                format!("{ty}.BlockDebug{}", &key[at..])
            }
            None => key,
        }
    }

    fn ty(&self, ty: TypeId) -> String {
        self.writer.ty(ty)
    }

    /// The first function of an interface, which is the operator's.
    fn first_member(&self, interface: DeclId) -> Option<DeclId> {
        match &self.writer.program.type_decl(interface)?.shape {
            Shape::Interface { members, .. } => members.first().copied(),
            _ => None,
        }
    }

    fn kind(&self, x: &Call) -> &'static str {
        let program = self.writer.program;
        let Some(decl) = x.decl else {
            return match x.through {
                Some(_) => "Constructor",
                None => "Value",
            };
        };
        let of = &program.decls[decl];
        let module = &self.writer.sources[of.file].module;
        if program.text(of.name) == "check" && **module == *"std/testing" {
            return "Keyword";
        }
        if matches!(
            x.through,
            Some(Through {
                reach: Some(Reach::Impl(_)),
                ..
            })
        ) {
            return "Impl";
        }
        let nested = of.holder.is_none() && of.scope != program.files[of.file].scope;
        match of.kind {
            DeclKind::Function if nested => "Value",
            DeclKind::Function => "Function",
            DeclKind::HostFunction => "Host",
            DeclKind::Member => "Interface",
            DeclKind::Variant => "Variant",
            _ => "Constructor",
        }
    }

    fn call(&self, x: &Call) -> String {
        let kind = self.kind(x);
        let program = self.writer.program;
        // Go says of `self(x)` only that it builds.
        let through = x.through.as_ref().filter(|_| x.decl.is_some());
        let reach = through.and_then(|x| x.reach);
        let decl = match (x.decl, reach) {
            _ if kind == "Keyword" => None,
            (Some(decl), Some(Reach::Impl(block))) => Some(program.runs(block, decl)),
            (decl, _) => decl.or(x.copies),
        };
        let decl = decl.map_or(String::new(), |x| self.decl(x));
        let (form, block) = match reach {
            Some(Reach::Impl(block)) => ("ByImpl", self.block(block)),
            Some(Reach::Structure) => ("Structural", String::new()),
            Some(Reach::Held) => ("Dispatched", String::new()),
            Some(Reach::Instance) => ("PerInstance", String::new()),
            None => ("", String::new()),
        };
        let receiver = through.map_or(String::new(), |x| self.ty(x.receiver));
        let slots = x.slots.iter().map(|x| match x {
            Fill::Argument(at) => at.to_string(),
            Fill::Piped => "|".to_string(),
            Fill::Default(_) => "=".to_string(),
            Fill::Nothing => "-".to_string(),
        });
        let slots = slots.collect::<Vec<_>>().join(" ");
        format!("{kind} {decl} ({form} {block} {receiver}) {slots}")
    }

    fn defaults(&self, x: &Call) -> Option<String> {
        let slots = x.slots.iter().enumerate().filter_map(|(i, x)| match x {
            Fill::Default(Some(of)) => Some(format!("{i} {}", self.decl(*of))),
            _ => None,
        });
        let slots: Vec<String> = slots.collect();
        (!slots.is_empty()).then(|| slots.join(", "))
    }

    fn operator(&self, x: &Through) -> Option<String> {
        let program = self.writer.program;
        let interface = program.text(program.decls[x.interface].name);
        Some(match x.reach? {
            Reach::Impl(block) => {
                let args: Vec<String> = x.args.iter().map(|&x| self.ty(x)).collect();
                let member = self.first_member(x.interface)?;
                format!(
                    "ByImpl {interface}<{}> {} {}",
                    args.join(", "),
                    self.ty(x.receiver),
                    self.decl(program.runs(block, member))
                )
            }
            Reach::Structure => "Structural".to_string(),
            Reach::Held => "Dispatched".to_string(),
            Reach::Instance => format!("PerInstance {interface}"),
        })
    }

    fn display(&self, x: &Display) -> String {
        let program = self.writer.program;
        let mut method = String::new();
        let mut inside = Vec::new();
        let form = match &x.form {
            Form::Open => "Open",
            Form::Text => "Text",
            Form::Scalar => "Scalar",
            Form::Structure => "Structural",
            Form::Parts(parts) => {
                inside = parts.iter().map(|x| self.display(x)).collect();
                "Parts"
            }
            Form::Impl(block) => {
                let display = program.known.get(Item::Display);
                let member = display.and_then(|x| self.first_member(x));
                if let (Some(block), Some(member)) = (*block, member) {
                    method = self.decl(program.runs(block, member));
                }
                "Impl"
            }
            Form::Held => "Interface",
            Form::Instance => "TypeParam",
        };
        format!("{form} {} {method} [{}]", self.ty(x.ty), inside.join(", "))
    }

    fn held(&self, x: &Held) -> String {
        let by = x.by.iter().map(|x| match x {
            Some(x) => self.block(*x),
            None => "?".to_string(),
        });
        let by: Vec<String> = by.collect();
        let (value, into) = (self.ty(x.value), self.ty(x.into));
        format!("{value} into {into} by {}", by.join(", "))
    }

    fn walk(&self, x: &Walk) -> String {
        let (by, block) = match x.by {
            Walks::Std(item) => (format!("{item:?}"), String::new()),
            Walks::Impl(block) => ("Impl".to_string(), self.block(block)),
            Walks::Instance => ("Bound".to_string(), String::new()),
        };
        let item = x.item.map_or(String::new(), |x| self.ty(x));
        format!("{} of {item} by {by} {block}", self.ty(x.source))
    }

    fn places(&self, out: &mut Lines, file: FileId, table: &Table<Place>) {
        self.table(out, "ExpectedTypes", file, table, |x| Some(self.ty(x.ty)));
        self.table(out, "Coercions", file, table, |x| match &x.enters {
            Enters::Held(x) => Some(self.held(x)),
            _ => None,
        });
        self.table(out, "IterViews", file, table, |x| match &x.enters {
            Enters::Walked(x) => Some(self.walk(x)),
            _ => None,
        });
        self.table(out, "Conversions", file, table, |x| match &x.enters {
            Enters::Parts(x) => {
                let parts: Vec<String> = x.iter().map(|x| self.held(x)).collect();
                Some(parts.join("; "))
            }
            _ => None,
        });
    }

    fn patterns(&self, out: &mut Lines, file: FileId, table: &Table<Pattern>) {
        self.table(out, "PatternTypes", file, table, |x| Some(self.ty(x.ty)));
        self.table(out, "IrrefutablePatterns", file, table, |x| {
            Some(x.always.to_string())
        });
        self.table(out, "SubtypePatterns", file, table, |x| {
            let (subtype, tests) = x.subtype?;
            Some(format!("{} {tests}", self.ty(subtype)))
        });
        let program = self.writer.program;
        for (&at, x) in table.iter().filter(|x| x.0 .0 == file) {
            let head = self.syntax.heads.get(&at);
            let head = head.and_then(|&x| self.key(file, x));
            if let (Some(key), Some(variant)) = (head, x.variant) {
                let name = program.text(program.decls[variant].name);
                // A name with an owner starts where its pattern does, and Go
                // finds the pattern first.
                let key = match key.ends_with(":QualifiedType") {
                    true => self.inside(file, at.1, "/0:QualifiedType"),
                    false => key.to_string(),
                };
                out.insert(("PatternVariants", key), name.to_string());
            }
        }
    }

    fn within(&self, file: FileId, x: Within) -> String {
        let program = self.writer.program;
        let test = |at| self.syntax.tests.get(&(file, at)).cloned();
        match x {
            Within::Function(decl) => format!("fn {}", program.text(program.decls[decl].name)),
            Within::Lambda => "lambda".to_string(),
            Within::Test(at) => format!("test \"{}\"", test(at).unwrap_or_default()),
            Within::Setup(at) => format!("setup of group \"{}\"", test(at).unwrap_or_default()),
            Within::Attached(at) => {
                let mut decls = program.decls.iter();
                let of = decls.find(|x| x.1.file == file && x.1.node == Some(at));
                let name = of.map_or("impl", |x| program.text(x.1.name));
                format!("attached test for {name}")
            }
            Within::Row => "subtests row".to_string(),
        }
    }

    /// What a call says of the name that it calls.
    fn callee(&self, x: &Call) -> Option<String> {
        let program = self.writer.program;
        let mut out = Vec::new();
        let args = x.instance.iter();
        let args = args.map(|&(param, ty)| format!("{}={}", self.param(param), self.ty(ty)));
        out.extend(args);
        if let Some(through) = &x.through {
            out.push(format!("self={}", self.ty(through.receiver)));
            out.extend(self.of_impl(through));
        }
        out.sort_unstable();
        out.dedup();
        if let (Some(through), Some(decl)) = (&x.through, x.decl) {
            match through.reach {
                Some(Reach::Impl(block)) if program.decls[decl].holder.is_none() => {
                    out.push(format!(
                        "DispatchImpl {}",
                        self.decl(program.runs(block, decl))
                    ));
                }
                Some(Reach::Held | Reach::Instance | Reach::Structure) => {
                    let mut of = self.whole_name(through.interface);
                    let args: Vec<String> = through.args.iter().map(|&x| self.ty(x)).collect();
                    if !args.is_empty() {
                        of = format!("{of}<{}>", args.join(", "));
                    }
                    out.push(format!("CallInterface dyn {of}"));
                }
                _ => {}
            }
        }
        (!out.is_empty()).then(|| out.join("; "))
    }

    /// What each type parameter of the impl that answers is, which its head
    /// says beside what it is used for.
    fn of_impl(&self, x: &Through) -> Vec<String> {
        let program = self.writer.program;
        let Some(Reach::Impl(block)) = x.reach else {
            return Vec::new();
        };
        let Some(head) = program.head(block) else {
            return Vec::new();
        };
        let args = head.args.iter().zip(&x.args);
        let args = args.filter_map(|x| Some(((*x.0)?, *x.1)));
        let mut pairs: Vec<_> = args.chain([(head.receiver, x.receiver)]).collect();
        let mut out = Vec::new();
        while let Some((of, is)) = pairs.pop() {
            match (program.types.kind(of), program.types.kind(is)) {
                (TypeKind::Param(param), _) if head.params.contains(param) => {
                    out.push(format!("{}={}", self.param(*param), self.ty(is)));
                }
                (TypeKind::Named(_, of), TypeKind::Named(_, is)) => {
                    pairs.extend(of.iter().copied().zip(is.iter().copied()));
                }
                (TypeKind::Tuple(of), TypeKind::Tuple(is)) => {
                    pairs.extend(of.iter().copied().zip(is.iter().copied()));
                }
                _ => {}
            }
        }
        out
    }

    /// Whether nothing a call passes says what a type parameter of what it
    /// calls is, only its place. Go records nothing there
    /// (rust/go-defects.md).
    fn by_place(&self, x: &Call) -> bool {
        let program = self.writer.program;
        let params = match x.decl.map(|x| program.meaning(x)) {
            Some(Meaning::Function(x)) => program.types.as_func(x.ty).map(|x| &x.params[..]),
            Some(Meaning::Member(x)) => Some(&x.params[..]),
            _ => None,
        };
        let Some(params) = params else {
            return false;
        };
        let mut said = false;
        for &param in params {
            program.types.walk(param, &mut |x| {
                said |= matches!(x, TypeKind::Param(_));
            });
        }
        !said
    }

    /// A declaration's name after its module's.
    fn whole_name(&self, decl: DeclId) -> String {
        let decl = &self.writer.program.decls[decl];
        let name = self.writer.program.text(decl.name);
        format!("{}::{name}", self.writer.sources[decl.file].module)
    }

    fn param(&self, param: ParamId) -> String {
        let program = self.writer.program;
        program.text(program.types.params[param].name).to_string()
    }

    fn sites(&self, out: &mut Lines, file: FileId) {
        let of = &self.writer.program.elaboration;
        let mut slots = Vec::new();
        let mut put = |at: &(FileId, NodeId), line: String| {
            let pos = self.syntax.sites.get(at);
            if let Some(start) = pos.and_then(|x| self.writer.offset(file, *x)) {
                let at = format!("{}:{start}", self.writer.file_name(file));
                out.insert(("Sites", at), line);
            }
        };
        for (at, x) in of.calls.iter().filter(|x| x.0 .0 == file) {
            let line = self.callee(x).map_or(String::new(), |x| format!("; {x}"));
            put(at, format!("calls{line}"));
        }
        for (at, x) in of.references.iter().filter(|x| x.0 .0 == file) {
            if let Some(line) = self.callee(x) {
                put(at, line);
            }
        }
        // Go keeps what writes a slot at the brace that opens it.
        for (at, x) in of.slots.iter().filter(|x| x.0 .0 == file) {
            let key = self.key(file, at.1).unwrap_or_default();
            let place = key.rsplit_once(':').and_then(|x| x.0.rsplit_once('-'));
            let place = place.and_then(|x| x.0.rsplit_once(':'));
            let start = place.and_then(|x| Some((x.0, x.1.parse::<usize>().ok()?.checked_sub(1)?)));
            if let (Some((name, start)), Some(line)) = (start, self.callee(&x.by)) {
                slots.push((format!("{name}:{start}"), line));
            }
        }
        for (at, x) in of.tries.iter().filter(|x| x.0 .0 == file) {
            let mut line = format!("try {} in {}", self.ty(x.ty), self.within(file, x.within));
            if let Some(converts) = &x.converts {
                let member = self.first_member(converts.interface);
                if let (Some(Reach::Impl(block)), Some(member)) = (converts.reach, member) {
                    let of = self.decl(self.writer.program.runs(block, member));
                    line = format!("DispatchImpl {of}; {line}");
                }
            }
            put(at, line);
        }
        for (at, x) in of.musts.iter().filter(|x| x.0 .0 == file) {
            put(at, format!("must {}", self.ty(x.ty)));
        }
        for (at, x) in of.assertions.iter().filter(|x| x.0 .0 == file) {
            let key = self.key(file, at.1).unwrap_or_default();
            let keyword = match key.rsplit(':').next() {
                Some("Call") => "check",
                Some("Subtests") => "subtests",
                _ if self.refutes(file, at.1) => "refute",
                _ => "assert",
            };
            let (ty, within) = (self.ty(x.ty), self.within(file, x.within));
            put(at, format!("{keyword} {ty} {within}"));
        }
        for (at, x) in of.tagged.iter().filter(|x| x.0 .0 == file) {
            let key = self.key(file, at.1).unwrap_or_default();
            if key.ends_with("TaggedString") {
                let of = self.decl(self.builds(x));
                put(at, format!("DispatchImpl {of}"));
            }
        }
        out.extend(slots.into_iter().map(|x| (("Sites", x.0), x.1)));
    }

    /// The function that reads a literal.
    fn builds(&self, x: &Tagged) -> DeclId {
        let items = &self.writer.program.impls[x.by].items;
        let program = self.writer.program;
        let name = |x: &&DeclId| program.text(program.decls[**x].name) == "build";
        *items.iter().find(name).unwrap_or(&items[0])
    }

    fn refutes(&self, file: FileId, at: NodeId) -> bool {
        let pos = self.syntax.sites.get(&(file, at));
        let start = pos.and_then(|x| self.writer.offset(file, *x));
        start.is_some_and(|x| self.writer.sources[file].text[x..].starts_with("refute"))
    }

    /// The tables of what holds one type or one name.
    fn plain(&self, out: &mut Lines, file: FileId) {
        let program = self.writer.program;
        let of = &program.elaboration;
        self.table(out, "AppReads", file, &of.app_reads, |x| {
            let (app, name) = (self.whole_name(x.app), program.text(x.field));
            Some(format!("{app}.{name}: {}", self.ty(x.ty)))
        });
        self.table(out, "BindingFallbacks", file, &of.fallbacks, |x| {
            Some(x.map_or("null".to_string(), |x| self.ty(x)))
        });
        self.table(out, "DefaultedRefs", file, &of.references, |x| {
            self.defaults(x)
        });
        for (at, ty) in of.types.iter().filter(|x| x.0 .0 == file) {
            let key = match self.syntax.built.get(at) {
                Some(&(whole, path)) => Some(self.inside(file, whole, path)),
                // Go's impl has the name that a `derive` writes, first.
                None => self
                    .key(file, at.1)
                    .map(|x| x.trim_end_matches("#2").to_string()),
            };
            if let Some(key) = key {
                out.insert(("TypeExprTypes", key), self.ty(*ty));
            }
        }
        self.table(out, "TargetStructs", file, &of.targets, |x| {
            Some(self.ty(*x))
        });
        self.table(out, "TupleItems", file, &of.items, |x| Some(x.to_string()));
        self.table(out, "SubtypeLiterals", file, &of.ruled, |x| {
            let steps: Vec<String> = x.of.iter().map(|x| self.ty(x.ty)).collect();
            Some(format!("{} by {}", self.ty(x.ty), steps.join(", ")))
        });
        self.table(out, "ImplFuncTypeParams", file, &of.implements, |x| {
            let name = |x| {
                self.writer
                    .program
                    .text(self.writer.program.types.params[x].name)
            };
            let of = x.params.iter();
            let of = of.map(|x| format!("{}={}", name(x.0), name(x.1)));
            let mut of: Vec<String> = of.collect();
            of.sort_unstable();
            Some(of.join("; "))
        });
        self.table(out, "OwnTypeSpreads", file, &of.spreads, |x| {
            x.own.then(|| "true".to_string())
        });
        self.table(out, "IterViews", file, &of.spreads, |x| {
            x.walk.as_ref().map(|x| self.walk(x))
        });
        self.table(out, "TypedLiterals", file, &of.tagged, |x| {
            let interface = match x.checked {
                true => "CheckedLiteral",
                false => "Literal",
            };
            let slot = x.slot.map_or(String::new(), |x| self.ty(x));
            let failure = x
                .failure
                .as_ref()
                .map_or(String::new(), |x| self.display(x));
            Some(format!(
                "{interface} {} {slot} {failure}",
                self.whole_name(x.tag)
            ))
        });
        for (at, x) in of.rows.iter().filter(|x| x.0 .0 == file) {
            let Some(key) = self.key(file, at.1).map(str::to_string) else {
                continue;
            };
            let rows = self.syntax.rows.get(at).and_then(|&x| self.key(file, x));
            if let (Some(rows), Some(walk)) = (rows, &x.walk) {
                out.insert(("IterViews", rows.to_string()), self.walk(walk));
            }
            let table = match key.ends_with("GroupSubtests") {
                true => "GroupRowTypes",
                false => "SubtestsRowTypes",
            };
            out.insert((table, key), self.ty(x.row));
        }
    }

    fn recorded(&self, files: impl IntoIterator<Item = FileId>) -> Recorded {
        let mut out = Recorded::default();
        for file in files {
            out.lines.append(&mut self.lines_of(file));
            for (at, &call) in self.syntax.calls.iter().filter(|x| x.0 .0 == file) {
                if let (Some(arg), Some(call)) = (self.key(file, at.1), self.key(file, call)) {
                    out.calls.insert(arg.to_string(), call.to_string());
                }
            }
            self.written(&mut out, file);
            self.implied(&mut out, file);
        }
        out
    }

    fn written(&self, out: &mut Recorded, file: FileId) {
        let keys = self.keys.iter().find_map(|x| x.get(&file));
        out.written
            .extend(keys.into_iter().flat_map(|x| x.values().cloned()));
        for (at, &(whole, path)) in self.syntax.built.iter().filter(|x| x.0 .0 == file) {
            out.written.insert(self.inside(at.0, whole, path));
        }
        let name = self.writer.file_name(file);
        for node in &self.writer.sources[file].tree {
            if let Some(start) = self.writer.offset(file, node.head.span.start) {
                out.starts.insert(format!("{name}:{start}"));
            }
        }
        let program = self.writer.program;
        let patterns = program.elaboration.patterns.iter();
        for (at, x) in patterns.filter(|x| x.0 .0 == file) {
            let head = self.syntax.heads.get(at).and_then(|&x| self.key(file, x));
            let Some(head) = head else { continue };
            let mut names = match x.variant {
                Some(variant) => vec![program.text(program.decls[variant].name).to_string()],
                None => Vec::new(),
            };
            // A subtype's value is one of each type it narrows.
            let mut next = Some(x.subtype.map_or(x.ty, |x| x.0)).filter(|_| names.is_empty());
            while let Some(ty) = next {
                names.push(self.ty(ty));
                let decl = program.types.as_named(ty).map(|x| x.0);
                next = match decl.and_then(|x| program.type_decl(x)).map(|x| &x.shape) {
                    Some(Shape::Subtype { parents, .. }) => parents.first().copied(),
                    _ => None,
                };
            }
            out.implied.insert(("TypeExprTypes", head.to_string()));
            out.heads.insert(head.to_string(), names);
        }
    }

    fn implied(&self, out: &mut Recorded, file: FileId) {
        let program = self.writer.program;
        let of = &program.elaboration;
        let key = |at: &(FileId, NodeId)| self.key(at.0, at.1).map(str::to_string);
        for (at, x) in of.places.iter().filter(|x| x.0 .0 == file) {
            if program.values.get(at) == Some(&x.ty) {
                out.implied.extend(key(at).map(|x| ("ExpectedTypes", x)));
            }
        }
        for (at, &ty) in program.values.iter().filter(|x| x.0 .0 == file) {
            let leaves = {
                let decl = program.types.as_named(ty).map(|x| x.0);
                decl.is_some_and(|x| program.known.is(x, Item::Infallible))
            };
            let value = (self.ty(ty), leaves);
            out.values.extend(key(at).map(|x| (x, value)));
        }
        for at in self.syntax.tries.iter().filter(|x| x.0 == file) {
            out.tries.extend(key(at));
        }
        for (at, _) in of.spreads.iter().filter(|x| x.0 .0 == file) {
            out.implied.extend(key(at).map(|x| ("IterViews", x)));
        }
        for (at, x) in of.targets.iter().filter(|x| x.0 .0 == file) {
            if program.values.get(at) == Some(x) {
                out.implied.extend(key(at).map(|x| ("TargetStructs", x)));
            }
        }
        for (at, rows) in self.syntax.rows.iter().filter(|x| x.0 .0 == file) {
            if key(at).is_some_and(|x| x.ends_with(":GroupSubtests")) {
                out.implied
                    .extend(key(&(file, *rows)).map(|x| ("IterViews", x)));
            }
        }
        for &at in self.syntax.lists.iter().filter(|x| x.0 == file) {
            out.implied.extend(key(&at).map(|x| ("TypeExprTypes", x)));
        }
        for (at, x) in of.calls.iter().filter(|x| x.0 .0 == file) {
            let of_place = self.by_place(x);
            let builds = x.decl.is_none_or(|x| {
                let of = program.decls[x].kind;
                matches!(
                    of,
                    DeclKind::Struct | DeclKind::Distinct | DeclKind::Variant
                )
            });
            if builds && x.decl.is_some() {
                let args = self.syntax.calls.iter().filter(|x| x.1 == &at.1);
                let args = args.map(|x| *x.0).filter(|x| x.0 == file);
                let rules = args.chain([*at]).filter_map(|x| key(&x));
                out.implied.extend(rules.map(|x| ("SubtypeLiterals", x)));
            }
            let site = self.syntax.sites.get(at);
            let site = site.filter(|_| builds || of_place);
            if let Some(start) = site.and_then(|x| self.writer.offset(file, *x)) {
                let at = format!("{}:{start}", self.writer.file_name(file));
                out.implied.insert(("Sites", at));
            }
        }
    }

    fn lines_of(&self, file: FileId) -> Lines {
        let of = &self.writer.program.elaboration;
        let mut out = Lines::new();
        self.plain(&mut out, file);
        self.sites(&mut out, file);
        self.table(&mut out, "Calls", file, &of.calls, |x| Some(self.call(x)));
        for (at, name) in self.syntax.taps.iter().filter(|x| x.0 .0 == file) {
            if let (Some(key), Some(x)) = (self.key(file, at.1), of.references.get(&(file, *name)))
            {
                let mut x = x.clone();
                x.slots = vec![Fill::Piped];
                out.insert(("Calls", key.to_string()), self.call(&x));
            }
        }
        self.table(&mut out, "CallDefaults", file, &of.calls, |x| {
            self.defaults(x)
        });
        self.places(&mut out, file, &of.places);
        self.patterns(&mut out, file, &of.patterns);
        self.table(&mut out, "HoleDisplays", file, &of.shown, |x| {
            Some(self.display(x))
        });
        self.table(&mut out, "Operators", file, &of.operators, |x| {
            self.operator(x)
        });
        self.of_decls(&mut out, file);
        self.table(&mut out, "UnwrapFailures", file, &of.musts, |x| {
            x.failure.as_ref().map(|x| self.display(x))
        });
        out
    }

    /// What is noted of declarations: the `Debug` of a type in a body, what a
    /// generic rule is tried at, and what a function shows by `Debug`.
    fn of_decls(&self, out: &mut Lines, file: FileId) {
        let program = self.writer.program;
        let mut put = |table, decl: DeclId, line: String| {
            let of = &program.decls[decl];
            let key = of.node.filter(|_| of.file == file);
            if let Some(key) = key.and_then(|x| self.key(file, x)) {
                out.insert((table, key.to_string()), line);
            }
        };
        for (id, made) in &program.made {
            let ty = program.impls[*id].receiver.filter(|_| *made == Made::Name);
            let within = |x: &DeclId| program.decls[*x].scope != program.files[file].scope;
            if let Some(ty) = ty.filter(within) {
                put("BlockDebug", ty, "made".to_string());
            }
        }
        for (&decl, tries) in &program.tried {
            let lines: Vec<String> = tries.iter().map(|x| self.ty(x.base)).collect();
            put("SubtypeRuleChecks", decl, lines.join(", "));
        }
        for (&decl, params) in &program.inspected {
            let mut names: Vec<String> = params.iter().map(|&x| self.param(x)).collect();
            names.sort_unstable();
            put("InferredTypeParamBounds", decl, names.join(", "));
        }
    }

    fn table<T>(
        &self,
        out: &mut Lines,
        name: &'static str,
        file: FileId,
        table: &Table<T>,
        line: impl Fn(&T) -> Option<String>,
    ) {
        for (&(_, node), x) in table.iter().filter(|x| x.0 .0 == file) {
            if let (Some(key), Some(line)) = (self.key(file, node), line(x)) {
                out.insert((name, key.to_string()), line);
            }
        }
    }
}

/// Whether two say that a value goes into the same interfaces. Go names no
/// impl for some that have one, `?`.
fn is_held(want: &str, have: &str) -> bool {
    let split = |x: &str| -> Vec<String> {
        // The key of an impl that is not written has spaces in it.
        let mut parts = x.split("~impl").map(str::to_string);
        let first = parts.next().unwrap_or_default();
        let rest = parts.map(|x| {
            let (impl_, rest) = x.split_once(":ImplBlock").unwrap_or((&x, ""));
            format!("{}{rest}", impl_.replace(' ', "_"))
        });
        let whole: String = std::iter::once(first).chain(rest).collect();
        whole.split([' ', ';', ',']).map(str::to_string).collect()
    };
    let (want, have) = (split(want), split(have));
    let mut pairs = want.iter().zip(&have);
    want.len() == have.len() && pairs.all(|(want, have)| want == "?" || agrees(want, have))
}

/// Whether the types in two lines agree. In an interface's default Go has the
/// interface where the crate has `self`, the type that implements it.
fn agrees(want: &str, have: &str) -> bool {
    is_instance(want, have) || have.contains("'self") && is_instance(have, want)
}

/// Whether `ty` is `declared` with a type for each type parameter in it.
fn is_instance(declared: &str, ty: &str) -> bool {
    let Some(at) = declared.find('\'') else {
        return declared == ty;
    };
    let (Some(ty), rest) = (ty.strip_prefix(&declared[..at]), &declared[at + 1..]) else {
        return false;
    };
    let is_name = |x: char| x.is_alphanumeric() || x == '_';
    let rest = rest.trim_start_matches(is_name);
    let mut depth = 0;
    let ends = ty.char_indices().map(|x| x.0).skip(1).chain([ty.len()]);
    let mut from = 0;
    for end in ends {
        for x in ty[from..end].chars() {
            depth += match x {
                '<' | '(' | '{' => 1,
                '>' | ')' | '}' => -1,
                _ => 0,
            };
        }
        from = end;
        if depth <= 0 && is_instance(rest, &ty[end..]) {
            return true;
        }
    }
    false
}

/// How the two sides of some programs compare.
#[derive(Default)]
pub struct Compared {
    /// For each table, how many entries agree, how many Go has, and how many
    /// the crate alone has.
    agree: BTreeMap<&'static str, (usize, usize, usize)>,
    /// For each table, how many of Go's are about trees that it writes itself.
    made: BTreeMap<&'static str, usize>,
    differ: BTreeMap<String, usize>,
    kinds: BTreeMap<String, usize>,
    shown: Vec<String>,
}

/// Go says at the literal in `Few([1, 2])` that it is held to Few's rules, and
/// the crate says it of the call, whose value is a Few. Such an entry goes to
/// the call, and the literal's place is what the crate has.
fn on_the_call(want: &mut Lines, have: &Lines, calls: &OnlyIn) {
    let mut moved = Vec::new();
    for (arg, call) in calls {
        let at = |key: &str| ("SubtypeLiterals", key.to_string());
        let theirs = want.get(&at(arg));
        if theirs.is_some() && theirs == have.get(&at(call)) && theirs != have.get(&at(arg)) {
            moved.push((arg, call));
        }
    }
    let taken = moved.iter().map(|(arg, call)| {
        let line = want.remove(&("SubtypeLiterals", arg.to_string()));
        (*call, line.unwrap_or_default())
    });
    let taken: Vec<_> = taken.collect();
    for (arg, _) in moved {
        let place = ("ExpectedTypes", arg.to_string());
        match have.get(&place) {
            Some(line) => want.insert(place, line.clone()),
            None => want.remove(&place),
        };
    }
    for (call, line) in taken {
        want.insert(("SubtypeLiterals", call.clone()), line);
    }
}

/// What Go says at a site, as far as it says it there. The type arguments
/// that its reader takes from the call's type are the crate's, and what a
/// call reaches is in `Calls`.
///
/// Go leaves the impl of a function that is named and not called to the IR
/// builder, which finds it from the type.
fn same_site(want: &str, have: &str) -> bool {
    let have: Vec<&str> = have.split("; ").collect();
    let calls = have.contains(&"calls");
    let mut want = want.split("; ").filter(|x| !(calls && is_reach(x)));
    want.all(|x| {
        let left = x.starts_with("CallInterface ") && have.iter().any(|x| is_reach(x));
        left || have.iter().any(|y| agrees(x, y))
    })
}

fn is_reach(part: &str) -> bool {
    part.starts_with("DispatchImpl ") || part.starts_with("CallInterface ")
}

/// Whether the crate says more at a site than what `Calls` has and that a
/// function calls itself for its own type parameters, which Go says nothing
/// of there.
fn says_more(line: &str) -> bool {
    let own = |x: &str| x.split_once("='").is_some_and(|x| x.0 == x.1);
    let known = |x: &str| x == "calls" || x.starts_with("self=") || own(x);
    let calls = line.starts_with("calls");
    !line.split("; ").all(|x| known(x) || calls && is_reach(x))
}

impl Compared {
    fn add(&mut self, want: &mut Lines, of: &Recorded) {
        let have = &of.lines;
        on_the_call(want, have, &of.calls);
        // Go has no type for a head that builds a value, `Set` in `Set[1]`.
        let no_type = |key: &(&str, String), line: &str| key.0 == "TypeExprTypes" && line == "null";
        for (key, want) in want.iter().filter(|x| !no_type(x.0, x.1)) {
            if !have.contains_key(key) && of.is_made(key) {
                *self.made.entry(key.0).or_default() += 1;
                continue;
            }
            let counts = self.agree.entry(key.0).or_default();
            counts.1 += 1;
            let have = have.get(key);
            let head = of.heads.get(&key.1);
            let value = of.values.get(&key.1);
            let says_nothing = value.is_some_and(|x| x.1 || x.0 == *want);
            if key.0 == "ExpectedTypes" && have.is_none() && says_nothing {
                counts.0 += 1;
                continue;
            }
            let tried = of.tries.contains(&key.1);
            if tried && key.0 == "Conversions" && want.is_empty() {
                continue;
            }
            let agrees = match key.0 {
                "TypeExprTypes" if have.is_none() => {
                    head.is_some_and(|x| x.iter().any(|x| is_named(want, x)))
                }
                "Sites" => have.is_some_and(|x| same_site(want, x)),
                "ExpectedTypes" if tried => have.is_some_and(|x| agrees(held(want), held(x))),
                "ExpectedTypes" | "Calls" => have.is_some_and(|x| agrees(want, x)),
                "Coercions" | "Conversions" => have.is_some_and(|x| is_held(want, x)),
                _ => have.is_some_and(|x| x == want || x.contains("'self") && agrees(want, x)),
            };
            if agrees {
                counts.0 += 1;
                continue;
            }
            let how = have.map_or("missing", |_| "differs");
            let have = have.map_or("", |x| x);
            self.differs(key, how, format!("  Go   {want}\n  Rust {have}"));
        }
        for (key, have) in have.iter().filter(|x| !want.contains_key(x.0)) {
            if key.0 == "Sites" && !says_more(have) || of.implied.contains(key) {
                continue;
            }
            self.agree.entry(key.0).or_default().2 += 1;
            self.differs(key, "alone", format!("  Rust alone {have}"));
        }
    }

    fn differs(&mut self, (table, at): &(&'static str, String), how: &str, sides: String) {
        let line = format!("{table} {}", listed(at));
        *self.differ.entry(line).or_default() += 1;
        let kind = format!("{table} {how} {}", form_of(at));
        *self.kinds.entry(kind).or_default() += 1;
        self.shown.push(format!("{table} {at}\n{sides}"));
    }

    /// Each kind of difference after how many there are.
    pub fn kinds(&self) -> impl Iterator<Item = String> + '_ {
        self.kinds.iter().map(|(x, n)| format!("{x} {n}"))
    }

    /// Adds what another program, `name`, came to.
    pub fn join(&mut self, other: Compared, name: &str) {
        for (table, (agree, total, more)) in other.agree {
            let counts = self.agree.entry(table).or_default();
            *counts = (counts.0 + agree, counts.1 + total, counts.2 + more);
        }
        for (table, n) in other.made {
            *self.made.entry(table).or_default() += n;
        }
        for (kind, n) in other.kinds {
            *self.kinds.entry(kind).or_default() += n;
        }
        let shown = other.shown.into_iter();
        match name {
            "" => self.shown.extend(shown),
            _ => self.shown.extend(shown.map(|x| format!("{name} {x}"))),
        }
    }

    pub fn report(&self) {
        for (table, (agree, total, more)) in &self.agree {
            let made = self.made.get(table).unwrap_or(&0);
            println!(
                "{table}: {agree} of {total} agree, {more} of the crate's own, {made} of trees Go \
                 writes"
            );
        }
        if let Some(path) = std::env::var_os("NOMI_CHECK_SHOW_ELABORATION") {
            fs::write(path, self.shown.join("\n")).expect("the differences are written");
        }
    }
}

impl Recorded {
    /// Whether an entry is about a tree that Go writes itself: the functions
    /// of a `derive` and the others the checker makes, what a `phrase`, a
    /// `noun` and an `embed` give, and an `Html` literal's calls. It is of a
    /// node that no file has. The crate writes none of them, and records what
    /// each is made from (`nomi_check::made`).
    fn is_made(&self, (table, at): &(&str, String)) -> bool {
        match *table {
            "Sites" => self.starts.contains(at) || at.contains('~'),
            _ => !self.written.contains(at),
        }
    }
}

/// The first type argument of `ty`.
fn held(ty: &str) -> &str {
    let args = ty.split_once('<').map_or("", |x| x.1);
    let mut depth = 0;
    let end = args.find(|x| {
        match x {
            '<' | '(' | '{' => depth += 1,
            '>' | ')' | '}' => depth -= 1,
            _ => {}
        }
        depth < 0 || depth == 0 && x == ','
    });
    &args[..end.unwrap_or(args.len())]
}

/// Whether `ty` is the type `name`, of any type arguments.
fn is_named(ty: &str, name: &str) -> bool {
    let whole = |x: &str| x.split('<').next().unwrap_or_default().to_string();
    let (ty, name) = (whole(ty), whole(name));
    ty == name || ty.rsplit("::").next() == Some(&*name)
}

/// The form of the node an entry is about: `Call`, or `name` for the place of
/// one.
fn form_of(at: &str) -> &str {
    let node = at.split_once(".nomi:").map_or(at, |x| x.1);
    let form = node.rsplit(':').next().unwrap_or_default();
    match form.starts_with(|x: char| x.is_ascii_digit()) {
        true => "name",
        false => form,
    }
}

/// How the records of a program's own `files` compare with Go's.
pub fn compared(
    sources: &Sources,
    program: &Program,
    (files, std_keys): (&BTreeMap<FileId, String>, &Keys),
    rows: &Path,
) -> Compared {
    let mut writer = Writer::new(sources, program);
    writer.names = files.clone();
    let own = files.keys().map(|&x| (x, keys(&writer, x))).collect();
    let records = Records {
        keys: [std_keys, &own],
        syntax: &syntax(&writer),
        writer: &writer,
    };
    let mut out = Compared::default();
    out.add(
        &mut expected(rows),
        &records.recorded(files.keys().copied()),
    );
    out
}

/// Every record of std is Go's but the ones `elaboration.txt` lists.
/// `NOMI_CHECK_WRITE=1` writes the list again, and
/// `NOMI_CHECK_SHOW_ELABORATION=<file>` writes both sides of each that is not
/// there.
#[test]
fn std_elaboration_agrees_with_go() {
    let Some(cases) = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from) else {
        println!("skipped: NOMI_CHECK_CASES names no directory of cases");
        return;
    };
    let (sources, program) = super::check();
    let writer = Writer::new(&sources, &program);
    let all = all_keys(&writer);
    let records = Records {
        writer: &writer,
        keys: [&all; 2],
        syntax: &syntax(&writer),
    };
    let mut found = Compared::default();
    for file in sources.ids() {
        let dir = sources[file].module.replace('/', "__");
        let mut want = expected(&cases.join("std").join(dir).join("elaboration.jsonl"));
        found.add(&mut want, &records.recorded([file]));
    }
    found.report();
    let now: Vec<String> = found
        .differ
        .iter()
        .map(|(at, n)| format!("{n} {at}"))
        .collect();
    super::programs::held("tests/std/elaboration.txt", now.iter().map(String::as_str));
}

/// A slot that is an attribute's whole value writes the attribute, so the
/// literal's own text ends before it and the space there.
#[test]
fn a_slot_that_writes_its_attribute_says_which() {
    let text = "import std::html.Html\n\n\
        fn box(on: Bool, tip: Option<String>) -> Html\n    \
        Html\"<input id='${1}' checked=${on}  Title = ${tip}>\"\nend\n";
    let mut sources = crate::std_sources();
    let file = sources.add("", "main", text);
    let file = file.unwrap_or_else(|_| panic!("the program does not parse"));
    let program = nomi_check::check(&sources);
    let own = program.diagnostics.iter().filter(|x| x.file == file);
    let errors: Vec<String> = own.map(|x| x.problem.message(&program)).collect();
    assert_eq!(errors, [""; 0]);
    let slots = program.elaboration.slots.iter();
    let slots = slots.filter(|x| x.0 .0 == file);
    let slots = slots.filter_map(|x| x.1.attribute.as_ref());
    let mut found: Vec<_> = slots.map(|x| (&*x.name, x.starts)).collect();
    found.sort_unstable();
    assert_eq!(found, [("Title", 0), ("checked", "'".len())]);
}
