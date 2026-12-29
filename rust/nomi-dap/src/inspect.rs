//! What a client reads of a stopped program (internal/dap/requests.go,
//! captured.go, steptarget.go and protocol.go).
//!
//! A frame's scopes are its names, the pipeline that it is in or finished
//! last, and each `io.capture` or `io.replay` that it is inside. What a
//! program writes inside one of those is not in its output, so its scope is
//! the only place that shows it: `output` is all of it, and `transcript` has
//! each line that was read written in. A replay also has the lines of its
//! script that were read and that are to come, and `diverged` when the
//! transcript is not the script's any more.

use std::collections::HashMap;

use nomi_lsp::library::Library;
use nomi_syntax::ast::{Call, Ident, Lambda};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_text::literal::string_literal;
use nomi_vm::{Captured, DebugSession, FrameId, Inspected, Position, TargetId, Variable};
use serde_json::{json, Map, Value};

use crate::client::{count, range, some, Answer, Request};
use crate::session::Session;

/// How many parts a request for no page is given. An entry after them says how
/// many more there are.
const UNPAGED: usize = 1000;

/// The number of the first label frame. Those of the engine's frames are far
/// below it.
const LABELS: i64 = 1 << 20;

/// What the client was given numbers for since the program went on last.
#[derive(Default)]
pub struct Handed {
    frames: Vec<Frame>,
    /// The number of the last label.
    labels: i64,
    /// The label that was the last one when the program went on.
    old_labels: i64,
    values: Vec<Valued>,
    /// The number of each frame's names among the values.
    names: HashMap<i64, usize>,
    targets: Vec<TargetId>,
}

/// What a frame's number names.
#[derive(Clone, Copy)]
pub enum Frame {
    Nomi(FrameId),
    /// An operation of the engine's, which has no names.
    Native(FrameId),
    /// The label below a frame that a tail call left alone.
    Label,
}

impl Frame {
    pub fn id(self) -> Option<FrameId> {
        match self {
            Frame::Nomi(id) | Frame::Native(id) => Some(id),
            Frame::Label => None,
        }
    }
}

/// What has parts.
#[derive(Clone)]
enum Valued {
    Names(FrameId),
    Pipeline(FrameId),
    /// One of a frame's captures, by its place among them.
    Captured(FrameId, usize),
    Lines(Vec<String>),
    Value(Inspected),
}

impl Handed {
    pub fn forget(&mut self) {
        *self = Handed {
            labels: self.labels,
            old_labels: self.labels,
            ..Handed::default()
        };
    }

    pub fn frame(&self, id: i64) -> Option<Frame> {
        if (LABELS + self.old_labels + 1..=LABELS + self.labels).contains(&id) {
            return Some(Frame::Label);
        }
        nth(&self.frames, id).copied()
    }

    pub fn target(&self, id: i64) -> Option<TargetId> {
        nth(&self.targets, id).copied()
    }

    fn value(&mut self, value: Valued) -> usize {
        self.values.push(value);
        self.values.len()
    }

    /// An entry of the tree, with a number when it has parts.
    pub fn variable(&mut self, name: &str, ty: &str, value: &Inspected) -> Value {
        let mut out = json!({
            "name": name,
            "value": value.text(),
            "type": some(ty),
            "variablesReference": 0,
        });
        let parts = value.len();
        if parts > 0 {
            out["variablesReference"] = self.value(Valued::Value(value.clone())).into();
            let kind = match is_indexed(value) {
                true => "indexedVariables",
                false => "namedVariables",
            };
            out[kind] = parts.into();
        }
        out
    }

    fn lines(&mut self, name: &str, ty: &str, text: String, lines: Vec<String>) -> Value {
        let parts = lines.len();
        let id = match parts {
            0 => 0,
            _ => self.value(Valued::Lines(lines)),
        };
        json!({
            "name": name,
            "value": text,
            "type": ty,
            "variablesReference": id,
            "indexedVariables": count(parts),
        })
    }

    /// A text as one String whose parts are its lines.
    fn text(&mut self, name: &str, text: &str) -> Value {
        let lines = match text {
            "" => Vec::new(),
            text => {
                let text = text.strip_suffix('\n').unwrap_or(text);
                text.split('\n').map(str::to_string).collect()
            }
        };
        self.lines(name, "String", quoted(text), lines)
    }

    fn list(&mut self, name: &str, lines: &[String]) -> Value {
        let items: Vec<String> = lines.iter().map(|x| quoted(x)).collect();
        let text = format!("[{}]", items.join(", "));
        self.lines(name, "List<String>", text, lines.to_vec())
    }
}

/// What the number `id`, from 1, names.
fn nth<T>(all: &[T], id: i64) -> Option<&T> {
    all.get(usize::try_from(id).ok()?.checked_sub(1)?)
}

fn quoted(text: &str) -> String {
    string_literal(text.as_bytes())
}

/// Whether a value's parts are items, which a client asks for by the page.
fn is_indexed(value: &Inspected) -> bool {
    matches!(&*value.type_name(), "List" | "Vector" | "Set")
}

/// The entry for the parts that a request for no page is not given.
fn more(left: usize) -> Value {
    let text = format!("{left} more; a client that pages variables shows them");
    json!({"name": "…", "value": text, "variablesReference": 0})
}

/// The places in the source that the client was given numbers for.
#[derive(Default)]
pub struct Places(Vec<Position>);

impl Places {
    /// The number of `pos`, or null when the source does not have it.
    fn number(&mut self, pos: Option<&Position>) -> Value {
        let Some(pos) = pos.filter(|x| x.line > 0 && !x.file.is_empty()) else {
            return Value::Null;
        };
        let at = self.0.iter().position(|x| x == pos).unwrap_or_else(|| {
            self.0.push(pos.clone());
            self.0.len() - 1
        });
        (at + 1).into()
    }
}

/// The source that positions call `file`, as a client opens it.
pub fn source(std: &Library, file: &str) -> Value {
    let module = std_module(file);
    let path = match module.and_then(|x| std.file(x)) {
        Some(path) => path.display().to_string(),
        None => file.to_string(),
    };
    let name = path.rsplit('/').next().unwrap_or_default();
    let hint = module.map(|_| "deemphasize");
    json!({"name": name, "path": path, "presentationHint": hint})
}

/// The module of std that positions call `file`. A program's own files have
/// whole paths.
fn std_module(file: &str) -> Option<&str> {
    file.strip_prefix("std/")?.strip_suffix(".nomi")
}

impl Session {
    pub fn threads(&self) -> Value {
        let threads = self.run.as_ref().map(DebugSession::threads);
        let threads = threads.filter(|x| !x.is_empty() && !self.config.no_debug);
        let threads = match threads {
            Some(threads) => {
                let threads = threads.iter();
                threads
                    .map(|x| json!({"id": x.id, "name": x.name}))
                    .collect()
            }
            // A client has to show one when none runs.
            None => json!([{"id": 1, "name": "main"}]),
        };
        json!({"threads": threads})
    }

    pub fn stack(&mut self, request: &Request) -> Answer {
        let thread = request.thread();
        let frames = self.run.as_ref().map(|run| run.stack(thread));
        let frames = frames.filter(|x| !x.is_empty());
        let frames = frames.ok_or_else(|| format!("thread {thread} is running"))?;
        let mut out = Vec::new();
        for frame in frames {
            self.handed.frames.push(match frame.native {
                true => Frame::Native(frame.id),
                false => Frame::Nomi(frame.id),
            });
            let mut source = source(&self.std, &frame.pos.file);
            let is_std = std_module(&frame.pos.file).is_some();
            if !self.config.just_my_code {
                // A client shows the first frame that is not deemphasized, and
                // a user who steps into std looks there.
                source["presentationHint"] = Value::Null;
            }
            let hint = (frame.native || is_std).then_some("subtle");
            out.push(json!({
                "id": self.handed.frames.len(),
                "name": frame.name,
                "line": frame.pos.line,
                "column": frame.pos.col.max(1),
                "source": source,
                "presentationHint": hint,
            }));
            if frame.replaced {
                self.handed.labels += 1;
                out.push(json!({
                    "id": LABELS + self.handed.labels,
                    "name": "(tail call)",
                    "line": 0,
                    "column": 0,
                    "presentationHint": "label",
                }));
            }
        }
        let total = out.len();
        let levels = match request.size("levels") {
            0 => total,
            levels => levels,
        };
        let page = out.into_iter().skip(request.size("startFrame"));
        let page: Vec<Value> = page.take(levels).collect();
        Ok(json!({"stackFrames": page, "totalFrames": total}))
    }

    pub fn scopes(&mut self, request: &Request) -> Answer {
        let id = request.int("frameId");
        let gone = || format!("no frame {id}; the program resumed");
        let frame = self.handed.frame(id).ok_or_else(gone)?;
        let (Frame::Nomi(frame), Some(run)) = (frame, &self.run) else {
            return Ok(json!({"scopes": []}));
        };
        let stages = run.pipeline(frame).len();
        let captured = run.captured(frame);
        let scope = |name: &str, hint: Option<&str>, value: usize, parts: usize| {
            json!({
                "name": name,
                "presentationHint": hint,
                "variablesReference": value,
                "namedVariables": count(parts),
                "expensive": false,
            })
        };
        let names = match self.handed.names.get(&id) {
            Some(names) => *names,
            None => self.handed.value(Valued::Names(frame)),
        };
        self.handed.names.insert(id, names);
        let mut out = vec![scope("Locals", Some("locals"), names, 0)];
        if stages > 0 {
            let value = self.handed.value(Valued::Pipeline(frame));
            out.push(scope("Pipeline", None, value, stages));
        }
        for (at, captured) in captured.iter().enumerate() {
            let parts = match &captured.view.replay {
                None => 2,
                Some(replay) => 4 + usize::from(diverged(replay).is_some()),
            };
            let value = self.handed.value(Valued::Captured(frame, at));
            let name = format!("Captured output ({})", captured.label);
            out.push(scope(&name, None, value, parts));
        }
        Ok(json!({"scopes": out}))
    }

    pub fn variables(&mut self, request: &Request) -> Answer {
        let id = request.int("variablesReference");
        let gone = || format!("no variables {id}; the program resumed");
        let of = nth(&self.handed.values, id).cloned().ok_or_else(gone)?;
        let run = self.run.as_ref().ok_or_else(gone)?;
        let page = Page::of(request);
        let variables = match of {
            Valued::Names(frame) => {
                let names = run.variables(frame);
                self.named(&names)
            }
            Valued::Pipeline(frame) => {
                let stages = run.pipeline(frame);
                self.named(&stages)
            }
            Valued::Captured(frame, at) => {
                let captured = run.captured(frame).into_iter().nth(at);
                self.captured(&captured.ok_or_else(gone)?)
            }
            Valued::Lines(lines) => {
                let (from, count, left) = page.within(lines.len(), true);
                let shown = lines.iter().enumerate().skip(from).take(count);
                let line = |(at, line): (usize, &String)| {
                    let name = format!("[{at}]");
                    json!({
                        "name": name,
                        "value": quoted(line),
                        "type": "String",
                        "variablesReference": 0,
                    })
                };
                shown.map(line).chain(left.map(more)).collect()
            }
            Valued::Value(value) => {
                let (from, count, left) = page.within(value.len(), is_indexed(&value));
                let parts = value.children(from, count);
                let handed = &mut self.handed;
                let parts = parts
                    .iter()
                    .map(|x| handed.variable(&x.name, &x.value.type_name(), &x.value));
                parts.chain(left.map(more)).collect()
            }
        };
        let variables: Vec<Value> = variables;
        Ok(json!({"variables": variables}))
    }

    fn named(&mut self, names: &[Variable]) -> Vec<Value> {
        let shown = names.iter().map(|x| {
            let mut out = self.handed.variable(&x.name, &x.ty, &x.value);
            if let Some(text) = x.text.as_ref().filter(|x| !x.is_empty()) {
                out["value"] = text.clone().into();
            }
            out["declarationLocationReference"] = self.places.number(x.bound.as_ref());
            out
        });
        shown.collect()
    }

    fn captured(&mut self, of: &Captured) -> Vec<Value> {
        let handed = &mut self.handed;
        let mut out = vec![
            handed.text("output", &of.view.output),
            handed.text("transcript", &of.view.transcript),
        ];
        if let Some(replay) = &of.view.replay {
            out.push(handed.list("input read", &replay.read));
            out.push(handed.list("input to come", &replay.unread));
            out.extend(diverged(replay).map(|text| {
                json!({
                    "name": "diverged",
                    "value": text,
                    "type": "String",
                    "variablesReference": 0,
                })
            }));
        }
        // Each is of the call that holds it.
        let site = self.places.number(of.site.as_ref());
        for variable in &mut out {
            variable["declarationLocationReference"] = site.clone();
        }
        out
    }

    pub fn location(&self, request: &Request) -> Answer {
        let id = request.int("locationReference");
        let pos = nth(&self.places.0, id).ok_or_else(|| format!("no location {id}"))?;
        let mut out = range(pos);
        out["source"] = source(&self.std, &pos.file);
        Ok(out)
    }

    pub fn targets(&mut self, request: &Request) -> Answer {
        let id = request.int("frameId");
        let gone = || format!("no frame {id}; the program resumed");
        let frame = self.handed.frame(id).ok_or_else(gone)?;
        let (Frame::Nomi(frame), Some(run)) = (frame, &self.run) else {
            return Ok(json!({"targets": []}));
        };
        let targets = run.targets(frame);
        self.handed.targets = targets.iter().map(|x| x.id).collect();
        let shown = targets.iter().enumerate().map(|(at, target)| {
            let written = self.written(&target.pos);
            let mut out = written
                .unwrap_or_else(|| json!({"line": target.pos.line, "column": target.pos.col}));
            out["id"] = (at + 1).into();
            out["label"] = target.label.clone().into();
            out
        });
        let shown: Vec<Value> = shown.collect();
        Ok(json!({"targets": shown}))
    }

    /// The range of the call, the lambda or the name at `pos`. The engine has
    /// where a call or a lambda starts, or the place of its `(`.
    fn written(&self, pos: &Position) -> Option<Value> {
        let file = match self.expressions.files.get(&pos.file) {
            Some(file) => *file,
            None => self
                .expressions
                .sources
                .find(pos.file.strip_suffix(".nomi")?)?,
        };
        let mut found = None;
        for node in &self.expressions.sources[file].tree {
            walk(node.view(), &mut |head, shape| {
                let is_one = cast::<Call>(shape).is_some() || cast::<Lambda>(shape).is_some();
                let is_name = cast::<Ident>(shape).is_some();
                if let Some(head) = head.filter(|x| x.span.is_known()) {
                    let is_at = |x: nomi_syntax::token::Pos| {
                        i64::from(x.line) == i64::from(pos.line)
                            && i64::from(x.col) == i64::from(pos.col)
                    };
                    let starts = (is_one || is_name) && is_at(head.pos);
                    if found.is_none() && (starts || is_one && is_at(head.span.start)) {
                        found = Some(head.span);
                    }
                }
                found.is_none()
            });
        }
        let span = found?;
        let out: Map<String, Value> = [
            ("line", span.start.line),
            ("column", span.start.col),
            ("endLine", span.end.line),
            ("endColumn", span.end.col),
        ]
        .into_iter()
        .map(|(name, at)| (name.to_string(), at.into()))
        .collect();
        Some(out.into())
    }
}

/// How a replay's transcript is not its script's, when it is not.
fn diverged(replay: &nomi_vm::ReplayView) -> Option<&str> {
    replay.diverged.as_deref().filter(|x| !x.is_empty())
}

/// Which parts a request is for.
struct Page<'a> {
    from: usize,
    /// 0 for all.
    count: usize,
    filter: &'a str,
}

impl Page<'_> {
    fn of(request: &Request) -> Page<'_> {
        Page {
            from: request.size("start"),
            count: request.size("count"),
            filter: request.text("filter"),
        }
    }

    /// The first part and how many, of `total` which are items or not, and how
    /// many a request for all of them does not get.
    fn within(&self, total: usize, is_indexed: bool) -> (usize, usize, Option<usize>) {
        let is_other = match self.filter {
            "indexed" => !is_indexed,
            "named" => is_indexed,
            _ => false,
        };
        let from = match is_other {
            true => total,
            false => self.from.min(total),
        };
        let left = total - from;
        match self.count {
            0 if left > UNPAGED => (from, UNPAGED, Some(left - UNPAGED)),
            0 => (from, left, None),
            count => (from, count.min(left), None),
        }
    }
}
