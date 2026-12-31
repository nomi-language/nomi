//! Types and texts as they are written: in the name of an instance, and in what
//! a program can print.

use std::fmt::Write;

use nomi_image::*;

/// `s` in double quotes, with escapes.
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

/// Whether `c` is written as itself. Rust's `Debug` escapes the same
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
/// and `None` for any other type.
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
