//! A function as text, in the form `TestCheckExport` (`vmhost`) writes the Go
//! builder's: what two builders' functions are compared in.
//!
//! The numbers of the text are given in the order of one walk, so they do
//! not depend on the order a builder makes blocks and temporaries in. The
//! names of an instruction and its fields are those of Go's `internal/ir`.
//! Every place a number is printed first is a place that gives it out.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use nomi_image::*;

/// `s` as Go's `strconv.Quote` writes it.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{b}' => out.push_str("\\v"),
            c if printable(c) => out.push(c),
            c if (c as u32) < 0x80 => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c if (c as u32) < 0x10000 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => {
                let _ = write!(out, "\\U{:08x}", c as u32);
            }
        }
    }
    out.push('"');
    out
}

/// Whether Go prints `c` as itself. Rust's `Debug` escapes the same
/// characters but for a combining mark that starts a string, which it writes
/// as an escape too.
fn printable(c: char) -> bool {
    if c == ' ' {
        return true;
    }
    if c.is_control() || (c.is_whitespace() && c != ' ') {
        return false;
    }
    if c.is_ascii() {
        return true;
    }
    // A letter before it keeps a combining mark from being escaped alone.
    let escaped = c.escape_debug().count() > 1;
    let mark = matches!(c as u32, 0x300..=0x36f | 0x483..=0x489 | 0x591..=0x5bd | 0x610..=0x61a
        | 0x64b..=0x65f | 0x900..=0x902 | 0x93a..=0x957 | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff
        | 0x20d0..=0x20f0 | 0x302a..=0x302f | 0x3099 | 0x309a | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f
        | 0xe0100..=0xe01ef);
    !escaped || mark
}

/// A type as Nomi writes it, without the module of a declared one's
/// arguments' interfaces: `rt`'s spelling, which a program can print.
pub fn val_type(image: &Image, ty: Option<ValTypeId>) -> String {
    let mut out = String::new();
    match ty {
        Some(ty) => write_type(image, ty, &mut out),
        None => out.push('_'),
    }
    out
}

/// What an instance of a generic type is known by, its name and arguments,
/// and `None` for any other type (`ValType.InstanceKey` in internal/ir).
pub fn instance_key(image: &Image, ty: ValTypeId) -> Option<String> {
    let t = &image[ty];
    let args = match t.kind {
        ValKind::Struct | ValKind::Enum => &t.elems[..],
        ValKind::Distinct => t.elems.get(1..)?,
        _ => return None,
    };
    if args.is_empty() {
        return None;
    }
    let args: Vec<String> = args.iter().map(|&x| val_type(image, Some(x))).collect();
    Some(format!("{}<{}>", sym_text(image, t.sym), args.join(", ")))
}

fn text(image: &Image, id: StrId) -> String {
    String::from_utf8_lossy(&image[id]).into_owned()
}

fn sym_text(image: &Image, sym: Option<SymbolId>) -> String {
    sym.map(|s| text(image, image[s].name)).unwrap_or_default()
}

fn write_type(image: &Image, ty: ValTypeId, out: &mut String) {
    let t = &image[ty];
    let list = |out: &mut String, open: &str, items: &[ValTypeId], close: &str| {
        out.push_str(open);
        for (i, &e) in items.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            write_type(image, e, out);
        }
        out.push_str(close);
    };
    let instance = |out: &mut String, args: &[ValTypeId]| {
        out.push_str(&sym_text(image, t.sym));
        if !args.is_empty() {
            list(out, "<", args, ">");
        }
    };
    match t.kind {
        ValKind::Struct | ValKind::Enum | ValKind::Handle => instance(out, &t.elems),
        ValKind::Distinct => match t.elems.split_first() {
            None => instance(out, &[]),
            Some((inner, args)) => {
                instance(out, args);
                list(out, "(", &[*inner], ")");
            }
        },
        ValKind::Iface => {
            out.push_str("dyn ");
            out.push_str(&sym_text(image, t.sym));
        }
        ValKind::Tuple => list(out, "(", &t.elems, ")"),
        ValKind::Record => {
            out.push('{');
            for (i, (&name, &e)) in t.names.iter().zip(t.elems.iter()).enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&text(image, name));
                out.push_str(": ");
                write_type(image, e, out);
            }
            out.push('}');
        }
        ValKind::List
        | ValKind::Set
        | ValKind::Vector
        | ValKind::Map
        | ValKind::Range
        | ValKind::Seq => {
            let name = match t.kind {
                ValKind::Seq => "Iter".to_string(),
                kind => format!("{kind:?}"),
            };
            out.push_str(&name);
            list(out, "<", &t.elems, ">");
        }
        ValKind::Func => {
            list(out, "(", &t.elems, ")");
            out.push_str(" -> ");
            out.push_str(&val_type(image, t.result));
        }
        ValKind::Never => out.push_str("Infallible"),
        _ => {
            let _ = write!(out, "{:?}", t.kind);
        }
    }
}

/// The name and the text of `func`, then of each function it makes a value
/// of. `name` is what `func` is called when it has no symbol of its own.
pub fn functions(image: &Image, func: FuncId, name: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let name = match image[func].sym {
        Some(sym) => symbol(image, Some(sym)),
        None => name.to_string(),
    };
    Printer::write(image, func, name, &HashMap::new(), &mut out);
    out
}

/// Every function of `image`, in the module that holds it, with the module's
/// rows.
pub fn image(image: &Image) -> String {
    let mut out = String::new();
    for module in &image.modules {
        let _ = writeln!(out, "module {}", quote(&text(image, module.name)));
        for row in &module.impls {
            let _ = writeln!(out, "  {}", dispatch(image, row));
        }
        let own = [
            &module.displays,
            &module.row_debugs,
            &module.equates,
            &module.hashes,
        ];
        for (table, rows) in TABLES.iter().zip(own) {
            for row in rows.iter() {
                let _ = writeln!(out, "  {}", answer(image, table, row.ty, row.func));
            }
        }
        let mut funcs = module.funcs.to_vec();
        funcs.extend(module.cells.iter().filter_map(|c| c.initializer));
        funcs.extend(module.tests.iter().map(|t| t.func));
        for func in funcs {
            let name = quote(&text(image, image[func].name));
            functions(image, func, &name)
                .iter()
                .for_each(|(_, text)| out.push_str(text));
        }
    }
    out
}

/// The rows of a type an interface's function is found by: the one a call
/// asks, and the one of the machine's own table `answers` it is in as well.
pub fn rows(image: &Image, row: &Impl, answers: Option<(usize, DisplayImpl)>) -> Vec<String> {
    let mut out = vec![dispatch(image, row)];
    if let Some((table, row)) = answers.and_then(|(n, row)| Some((TABLES.get(n)?, row))) {
        out.push(answer(image, table, row.ty, row.func));
    }
    out
}

fn answer(image: &Image, table: &str, ty: SymbolId, func: SymbolId) -> String {
    format!(
        "{table} type={} func={}",
        quote(&sym_text(image, Some(ty))),
        symbol(image, Some(func)),
    )
}

/// The machine's own tables, in the order [`crate::Builder::answers`]
/// numbers them.
const TABLES: [&str; 4] = ["display", "row_debug", "equates", "hashes"];

/// `dispatch method=@"main.Named.name" type="main.P" func=@"…"`
fn dispatch(image: &Image, row: &Impl) -> String {
    format!(
        "dispatch method={} type={} func={}",
        symbol(image, Some(row.method)),
        quote(&sym_text(image, Some(row.ty))),
        symbol(image, Some(row.func)),
    )
}

/// `sym`'s linkage name, or its own when it has none.
fn symbol(image: &Image, sym: Option<SymbolId>) -> String {
    let Some(sym) = sym else {
        return "_".into();
    };
    let sym = &image[sym];
    let link = text(image, sym.link);
    if link.is_empty() {
        quote(&text(image, sym.name))
    } else {
        format!("@{}", quote(&link))
    }
}

/// The numbering of the function being written.
struct Printer<'a> {
    image: &'a Image,
    name: String,
    file: StrId,
    temps: HashMap<Temp, usize>,
    order: Vec<Temp>,
    blocks: HashMap<BlockId, usize>,
    defers: HashMap<i64, usize>,
    /// The symbols the function and those around it bind.
    locals: HashMap<SymbolId, String>,
    counts: HashMap<StrId, usize>,
    nested: Vec<FuncId>,
    out: String,
}

/// The blocks from the first, each followed by those its terminator goes to
/// and then its fault block, all the way down; blocks nothing goes to come
/// last.
fn block_order(func: &Func) -> Vec<BlockId> {
    let mut done = HashSet::new();
    let mut order = Vec::new();
    for i in 0..func.blocks.len() {
        let mut work = vec![BlockId(i as u32)];
        while let Some(id) = work.pop() {
            let Some(block) = func.blocks.get(id.0 as usize) else {
                continue;
            };
            if !done.insert(id) {
                continue;
            }
            order.push(id);
            work.extend(block.fault.as_ref().map(|f| f.block));
            match &block.term {
                Some(Term::Jump(j)) => work.push(j.target),
                Some(Term::Branch(b)) => work.extend([b.if_false, b.if_true]),
                Some(Term::Return(_)) | None => {}
            }
        }
    }
    order
}

/// One field: its name in Go and its value, or none when Go leaves it out.
type Field = (&'static str, Option<String>);

impl<'a> Printer<'a> {
    fn write(
        image: &'a Image,
        id: FuncId,
        name: String,
        around: &HashMap<SymbolId, String>,
        out: &mut Vec<(String, String)>,
    ) {
        let func = &image[id];
        let mut p = Printer {
            image,
            name: name.clone(),
            file: func.pos.file,
            temps: HashMap::new(),
            order: Vec::new(),
            blocks: HashMap::new(),
            defers: HashMap::new(),
            locals: around
                .iter()
                .map(|(&s, name)| (s, format!("^{name}")))
                .collect(),
            counts: HashMap::new(),
            nested: Vec::new(),
            out: String::new(),
        };
        p.function(func);
        out.push((name.clone(), std::mem::take(&mut p.out)));
        for (i, &nested) in p.nested.iter().enumerate() {
            Printer::write(image, nested, format!("{name}/{}", i + 1), &p.locals, out);
        }
    }

    fn function(&mut self, func: &Func) {
        let order = block_order(func);
        for (i, &id) in order.iter().enumerate() {
            self.blocks.insert(id, i);
        }
        let blocks: Vec<&Block> = order
            .iter()
            .filter_map(|id| func.blocks.get(id.0 as usize))
            .collect();
        let mut params = Vec::new();
        for p in &func.params {
            self.bind(p.sym);
            let temp = self.temp(p.temp);
            params.push(format!("{} {temp}", self.sym(Some(p.sym))));
        }
        for block in &blocks {
            for instr in &block.instrs {
                if let Instr::Bind(b) = instr {
                    self.bind(b.sym);
                }
            }
        }
        let header = format!(
            "func {} {} ({}) in {} {}\n",
            self.name,
            quote(&self.str(func.name)),
            params.join(", "),
            self.str(func.pos.file),
            self.pos(&func.pos),
        );
        self.out.push_str(&header);
        if let Some(imp) = func.sym.and_then(|s| self.image[s].imp.as_ref()) {
            let line = format!(
                "  impl type={} interface={} func={}\n",
                quote(&self.str(imp.ty)),
                quote(&self.str(imp.interface)),
                quote(&self.str(imp.func)),
            );
            self.out.push_str(&line);
        }
        for (i, block) in blocks.iter().enumerate() {
            self.block(i, block);
        }
        for v in &func.vars {
            let temp = self.temp(v.temp);
            let line = self.fields(vec![
                ("Name", self.string(v.name)),
                ("Temp", Some(temp)),
                ("Type", self.string(v.ty)),
                ("Scope", Some(self.pos(&v.scope))),
                (
                    "Decl",
                    Some(self.pos(&v.decl)).filter(|_| v.decl != Pos::default()),
                ),
            ]);
            let _ = writeln!(self.out, "  var{line}");
        }
        for pipe in &func.pipes {
            let stages: Vec<String> = pipe
                .stages
                .iter()
                .map(|s| {
                    let fields = vec![
                        ("Text", self.string(s.text)),
                        ("Temp", Some(self.temp(s.temp))),
                        ("Pos", Some(self.pos(&s.pos))),
                    ];
                    format!("{{{}}}", self.fields(fields).trim())
                })
                .collect();
            let pos = self.pos(&pipe.pos);
            let _ = writeln!(self.out, "  pipe Pos={pos} Stages=[{}]", stages.join(" "));
        }
        for (i, t) in self.order.iter().enumerate() {
            let ty = func.types.get(t.0 as usize).copied().flatten();
            let _ = writeln!(self.out, "  type t{} {}", i + 1, val_type(self.image, ty));
        }
    }

    fn block(&mut self, number: usize, block: &Block) {
        let _ = write!(self.out, "  b{number} {}", quote(&self.str(block.label)));
        if let Some(fault) = &block.fault {
            let line = format!(
                " fault={} {}",
                self.block_name(fault.block),
                self.pos(&fault.pos)
            );
            self.out.push_str(&line);
        }
        let line = format!(" {}\n", self.pos(&block.pos));
        self.out.push_str(&line);
        for i in 0..=block.instrs.len() {
            for m in block.stmts.iter().filter(|m| m.index as usize == i) {
                let line = format!("    mark Stmt{:?} {}\n", m.kind, self.pos(&m.pos));
                self.out.push_str(&line);
            }
            if let Some(instr) = block.instrs.get(i) {
                let line = self.instr(instr);
                let _ = writeln!(self.out, "    {line}");
            }
        }
        let term = match &block.term {
            None => return,
            Some(Term::Jump(j)) => self.node(
                "Jump",
                vec![("target", Some(self.block_name(j.target)))],
                &j.pos,
            ),
            Some(Term::Branch(b)) => {
                let fields = vec![
                    ("cond", Some(self.temp(b.cond))),
                    ("ifTrue", Some(self.block_name(b.if_true))),
                    ("ifFalse", Some(self.block_name(b.if_false))),
                ];
                self.node("Branch", fields, &b.pos)
            }
            Some(Term::Return(r)) => {
                let fields = vec![
                    ("val", Some(self.temp(r.val))),
                    ("hasVal", flag(r.has_val)),
                    ("ctl", Some(format!("Ctl{:?}", r.ctl))),
                ];
                self.node("Return", fields, &r.pos)
            }
        };
        let _ = writeln!(self.out, "    {term}");
    }

    fn str(&self, id: StrId) -> String {
        text(self.image, id)
    }

    fn string(&self, id: StrId) -> Option<String> {
        let s = self.str(id);
        (!s.is_empty()).then(|| quote(&s))
    }

    fn block_name(&self, id: BlockId) -> String {
        format!("b{}", self.blocks.get(&id).copied().unwrap_or_default())
    }

    fn pos(&self, p: &Pos) -> String {
        if p.line == 0 {
            return "@_".into();
        }
        // The line of a position no text has is the Go tree's own number.
        let mut s = if p.synth {
            "@~".to_string()
        } else {
            format!("@{}:{}-{}:{}", p.line, p.col, p.end_line, p.end_col)
        };
        if p.file != self.file {
            let _ = write!(s, "({})", self.str(p.file));
        }
        s
    }

    fn temp(&mut self, t: Temp) -> String {
        if t == Temp::NONE {
            return "_".into();
        }
        let next = self.temps.len() + 1;
        let order = &mut self.order;
        let n = *self.temps.entry(t).or_insert_with(|| {
            order.push(t);
            next
        });
        format!("t{n}")
    }

    fn temps(&mut self, ts: &List<Temp>) -> Option<String> {
        if ts.is_nil() {
            return None;
        }
        let parts: Vec<String> = ts.iter().map(|&t| self.temp(t)).collect();
        Some(format!("[{}]", parts.join(" ")))
    }

    fn bind(&mut self, sym: SymbolId) {
        let s = &self.image[sym];
        if !self.str(s.link).is_empty() || self.locals.contains_key(&sym) {
            return;
        }
        let count = self.counts.entry(s.name).or_default();
        *count += 1;
        let count = *count;
        self.locals
            .insert(sym, format!("%{}.{count}", quote(&self.str(s.name))));
    }

    fn sym(&self, sym: Option<SymbolId>) -> String {
        match sym.and_then(|s| self.locals.get(&s)) {
            Some(name) => name.clone(),
            None => symbol(self.image, sym),
        }
    }

    fn some_sym(&self, sym: Option<SymbolId>) -> Option<String> {
        sym.map(|_| self.sym(sym))
    }

    fn fields(&self, fields: Vec<Field>) -> String {
        let mut out = String::new();
        for (name, value) in fields {
            if let Some(value) = value {
                let _ = write!(out, " {name}={value}");
            }
        }
        out
    }

    fn node(&self, name: &str, fields: Vec<Field>, pos: &Pos) -> String {
        format!("{name}{} {}", self.fields(fields), self.pos(pos))
    }

    fn defer_id(&mut self, id: i64) -> Option<String> {
        let next = self.defers.len() + 1;
        Some(self.defers.entry(id).or_insert(next).to_string())
    }

    fn call(&mut self, c: &Call) -> String {
        let fields = vec![
            ("dst", Some(self.temp(c.dst))),
            ("form", Some(format!("Callee{:?}", c.form))),
            ("callee", self.some_sym(c.callee)),
            ("fn", Some(self.temp(c.func))),
            ("keyAt", number(c.key_at)),
            ("args", self.temps(&c.args)),
            ("tail", flag(c.tail)),
            ("crosses", flag(c.crosses)),
        ];
        self.node("Call", fields, &c.pos)
    }

    fn instr(&mut self, instr: &Instr) -> String {
        let name = instr.kind();
        let (fields, pos) = match instr {
            Instr::Arith(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("lhs", Some(self.temp(i.lhs))),
                    ("rhs", Some(self.temp(i.rhs))),
                    ("op", Some(format!("Op{:?}", i.op))),
                    ("dom", Some(format!("Domain{:?}", i.dom))),
                    (
                        "over",
                        Some(match i.over {
                            Some(over) => format!("Overflow{over:?}"),
                            None => "exact".into(),
                        }),
                    ),
                ],
                i.pos,
            ),
            Instr::Call(c) => return self.call(c),
            Instr::Concat(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("parts", self.temps(&i.parts)),
                ],
                i.pos,
            ),
            Instr::Defer(i) => (
                vec![
                    ("id", self.defer_id(i.id)),
                    ("call", Some(self.call(&i.call))),
                    ("onError", flag(i.on_error)),
                ],
                i.pos,
            ),
            Instr::RunDefer(i) => (vec![("id", self.defer_id(i.id))], i.pos),
            Instr::FuncValue(i) => {
                let dst = self.temp(i.dst);
                self.nested.push(i.body);
                let body = format!("{}/{}", self.name, self.nested.len());
                (
                    vec![
                        ("dst", Some(dst)),
                        ("body", Some(body)),
                        ("self", flag(i.self_capture)),
                        ("keeps", flag(i.keeps)),
                        ("captures", self.temps(&i.captures)),
                    ],
                    i.pos,
                )
            }
            Instr::Assert(i) => {
                let head = vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("subj", Some(self.temp(i.subj))),
                    ("kw", Some(format!("Keyword{:?}", i.kw))),
                    ("text", self.string(i.text)),
                    ("mismatch", flag(i.mismatch)),
                ];
                let binding = i.binding.as_ref().map(|b| {
                    let val = self.temp(b.val);
                    let stages: Vec<String> = b
                        .stages
                        .iter()
                        .map(|s| {
                            let temp = self.temp(s.val);
                            let fields = vec![("Text", self.string(s.text)), ("Val", Some(temp))];
                            format!("{{{}}}", self.fields(fields).trim())
                        })
                        .collect();
                    let fields = vec![
                        ("Name", self.string(b.name)),
                        ("Expr", self.string(b.expr)),
                        ("Val", Some(val)),
                        (
                            "Stages",
                            (!b.stages.is_nil()).then(|| format!("[{}]", stages.join(" "))),
                        ),
                    ];
                    format!("{{{}}}", self.fields(fields).trim())
                });
                let mut fields = head;
                fields.push(("binding", binding));
                fields.push(("answer", Some(self.temp(i.answer))));
                (fields, i.pos)
            }
            Instr::Record(i) => (
                vec![
                    ("val", Some(self.temp(i.val))),
                    ("kind", Some(format!("Record{:?}", i.kind))),
                    ("text", self.string(i.text)),
                    ("suppress", flag(i.suppress)),
                    ("before", self.string(i.before)),
                    ("after", self.string(i.after)),
                ],
                i.pos,
            ),
            Instr::Iter(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("op", Some(format!("Iter{:?}", i.op))),
                    ("over", Some(format!("IterOver{:?}", i.over))),
                    ("sig", flag(i.sig)),
                    ("args", self.temps(&i.args)),
                ],
                i.pos,
            ),
            Instr::Compare(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("op", Some(format!("Op{:?}", i.op))),
                    ("shape", Some(format!("Val{:?}", i.shape))),
                    ("lhs", Some(self.temp(i.lhs))),
                    ("rhs", Some(self.temp(i.rhs))),
                    ("rank", flag(i.rank)),
                ],
                i.pos,
            ),
            Instr::Const(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("kind", Some(format!("Const{:?}", i.kind))),
                    ("num", number(i.num)),
                    ("flt", (i.flt.to_bits() != 0).then(|| float(i.flt))),
                    ("text", self.string(i.text)),
                    ("typ", self.some_sym(i.typ)),
                    ("big", Some(self.str(i.big)).filter(|s| !s.is_empty())),
                    ("sum", i.sum.map(|s| quote(&self.str(s)))),
                ],
                i.pos,
            ),
            Instr::Bind(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("src", Some(self.temp(i.src))),
                    ("sym", self.some_sym(Some(i.sym))),
                ],
                i.pos,
            ),
            Instr::Match(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("subj", Some(self.temp(i.subj))),
                    ("arg", Some(self.temp(i.arg))),
                    ("kind", Some(format!("Match{:?}", i.kind))),
                    ("sym", self.some_sym(i.sym)),
                    ("text", self.string(i.text)),
                    ("idx", number(i.idx)),
                    ("embeds", self.some_sym(i.embeds)),
                ],
                i.pos,
            ),
            Instr::NoMatch(i) => (vec![], i.pos),
            Instr::Not(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("val", Some(self.temp(i.val))),
                ],
                i.pos,
            ),
            Instr::Proj(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("subj", Some(self.temp(i.subj))),
                    ("kind", Some(format!("Proj{:?}", i.kind))),
                    ("sym", self.some_sym(i.sym)),
                    ("text", self.string(i.text)),
                    ("idx", number(i.idx)),
                    ("shape", Some(format!("Val{:?}", i.shape))),
                    ("field", self.string(i.field)),
                    ("embeds", self.some_sym(i.embeds)),
                    ("drop", number(i.drop)),
                ],
                i.pos,
            ),
            Instr::Make(i) => {
                let names: Vec<String> = i.names.iter().map(|&n| quote(&self.str(n))).collect();
                (
                    vec![
                        ("dst", Some(self.temp(i.dst))),
                        ("kind", Some(format!("Make{:?}", i.kind))),
                        ("typ", self.some_sym(i.typ)),
                        ("text", self.string(i.text)),
                        (
                            "names",
                            (!i.names.is_nil()).then(|| format!("[{}]", names.join(" "))),
                        ),
                        ("ops", self.temps(&i.ops)),
                        ("tail", Some(self.temp(i.tail))),
                        ("incl", flag(i.incl)),
                        ("embeds", self.some_sym(i.embeds)),
                    ],
                    i.pos,
                )
            }
            Instr::Slot(i) => {
                let ty = &self.image[i.ty];
                let ty = format!(
                    "{{{} Form{:?} {}}}",
                    quote(&self.str(ty.name)),
                    ty.form,
                    val_type(self.image, ty.val)
                );
                (
                    vec![("slot", Some(self.temp(i.slot))), ("ty", Some(ty))],
                    i.pos,
                )
            }
            Instr::Store(i) => (
                vec![
                    ("kind", Some(format!("Store{:?}", i.kind))),
                    ("sym", self.some_sym(Some(i.sym))),
                    ("src", Some(self.temp(i.src))),
                ],
                i.pos,
            ),
            Instr::Ref(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("kind", Some(format!("Ref{:?}", i.kind))),
                    ("sym", self.some_sym(Some(i.sym))),
                    ("keeps", flag(i.keeps)),
                ],
                i.pos,
            ),
            Instr::Copy(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("src", Some(self.temp(i.src))),
                ],
                i.pos,
            ),
            Instr::Render(i) => {
                let impls: Vec<String> = i
                    .impls
                    .iter()
                    .map(|p| {
                        let fields = vec![
                            ("Type", self.string(p.ty)),
                            ("Inst", self.string(p.inst)),
                            ("Fn", self.some_sym(Some(p.func))),
                        ];
                        format!("{{{}}}", self.fields(fields).trim())
                    })
                    .collect();
                (
                    vec![
                        ("dst", Some(self.temp(i.dst))),
                        ("src", Some(self.temp(i.src))),
                        ("kind", Some(format!("Render{:?}", i.kind))),
                        (
                            "impls",
                            (!i.impls.is_nil()).then(|| format!("[{}]", impls.join(" "))),
                        ),
                        ("erased", flag(i.erased)),
                    ],
                    i.pos,
                )
            }
            Instr::Try(i) => (
                vec![
                    ("src", Some(self.temp(i.src))),
                    ("text", self.string(i.text)),
                ],
                i.pos,
            ),
            Instr::Todo(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("reason", self.string(i.reason)),
                ],
                i.pos,
            ),
            Instr::Subtests(i) => (
                vec![
                    ("rows", Some(self.temp(i.rows))),
                    ("row", Some(self.temp(i.row))),
                    ("text", self.string(i.text)),
                    ("name", Some(self.temp(i.name))),
                    ("nameLine", number(i64::from(i.name_line))),
                    ("nameText", self.string(i.name_text)),
                ],
                i.pos,
            ),
            Instr::CtlRead(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("src", Some(self.temp(i.src))),
                    ("part", Some(format!("CtlPart{:?}", i.part))),
                ],
                i.pos,
            ),
            Instr::Unreachable(i) => (
                vec![
                    ("dst", Some(self.temp(i.dst))),
                    ("reason", self.string(i.reason)),
                ],
                i.pos,
            ),
        };
        self.node(name, fields, &pos)
    }
}

fn flag(on: bool) -> Option<String> {
    on.then(|| "true".into())
}

fn number(n: i64) -> Option<String> {
    (n != 0).then(|| n.to_string())
}

/// `f` as Go's `%g` with the shortest digits that read back.
fn float(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "+Inf" } else { "-Inf" }.into();
    }
    let text = format!("{f:e}");
    let (digits, exp) = text.split_once('e').unwrap_or((&text, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if !(-4..6).contains(&exp) {
        let sign = if exp < 0 { '-' } else { '+' };
        return format!("{digits}e{sign}{:02}", exp.abs());
    }
    format!("{f}")
}
