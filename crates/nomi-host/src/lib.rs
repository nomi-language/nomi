//! The host functions of std: those a Nomi signature names and an engine
//! answers, without the engine.
//!
//! [`find`] is the one lookup, by a function's printed name. A [`HostFn`] is
//! given its arguments, and its kind says what else: nothing, the program's
//! locale data, or the [`Context`], which is what an engine lets a host
//! function reach of the run that calls it. That is the clock, the standard
//! streams, the file system, what stands in for the programs it starts, its
//! display, its embedded files, its phrases and the locale data. None runs
//! Nomi code. One that needs a chunk of a stream the program makes, a call of
//! the program's or some time to pass answers [`Reply::Ask`], and goes on when
//! the engine has what it asked for (`ask`).
//!
//! `tests/cases.rs` checks what they answer against the committed cases.
//! Scripts of file operations hold `files`, and the recorded programs of
//! `nomi-vm` hold the others with an effect. No record starts a program of the
//! operating system, so unit tests hold that part of `processes`. A function
//! `find` does not have is one the engine does not run yet.
//!
//! Many of them are in `nomi-num`, `nomi-text`, `nomi-zones`, `nomi-locale`,
//! `nomi-phrase`, `nomi-regex` and `nomi-crypto`. The rest are here, in a file
//! for each module or kind of text: `calendar` has its `pattern`s, and `layout`
//! reads a moment for `http` and `toml`. The digests of `digest` are
//! RustCrypto's. The Unicode algorithms are `casing`, `segment` and `width`,
//! and `tables` and `text_tables` are generated. `value` reads arguments and
//! makes answers. `crypto` hands `nomi-crypto` what a program gives it, with
//! the machine's random numbers, which `random` reads.
//!
//! `incoming` is a text that `csv` and `xml` read as it comes. `streams` and
//! `writers` are the readers and the writers, `compress` makes one of each over
//! another, and `files` is the disk and the sandbox a test runs over. `processes` starts programs, or has a test's fake
//! answer for them. `system` is what the machine is, and `terminal` what the
//! standard streams are when they are the process's own. A function that can
//! fail for a reason of the world answers an `IoError`.
//!
//! # A new host function
//!
//! 1. Declare it as a `host fn` in `std/<module>.nomi`. One that only std is to
//!    call goes without `pub`, in the module's own `host` module
//!    (`std/csv/host.nomi`) when there are several.
//! 2. Name it in the `pure`, `localized` or `acting` function of the file here
//!    that has the job. A closure reads each argument as the type it asks for
//!    (`value::Arg`), and a value of another type is a fault.
//! 3. Say what it is to an effect list, in a line of `crossings.txt`
//!    (nomi-effects crate doc, "What a host function is").
//! 4. Add its cases to `tests/cases`.
//!
//! An `Int` has no largest. A function that takes an `i64` needs a parameter of
//! the type `Int64`, or of another that holds none larger. One that takes a
//! plain `Int` says what a large one means: an error, or as much as the largest
//! that it can use (`Int::saturated`), as a wait of longer than any clock
//! counts does.
//!
//! # What a call acts through
//!
//! A program's files are behind one value, a [`FileSystem`]. `fs/host.here`
//! answers that of the running call, and every other operation acts through the
//! one that it is handed. So a path is confined in one place, the file system
//! that a `Dir` holds, and a test's sandbox takes the place of the disk for all
//! of std. The disk and the sandbox answer alike, and
//! `std::fs::testing.conformance` holds each to the same rules. The programs
//! that a test fakes and the display come from the running call too
//! ([`Context`]).
//!
//! The disk is written once (`files/disk.rs`) over a module for each kind of
//! system, `posix` with `unix` or `wasi`, or `windows`. That says what one
//! operation does at one place and how a path is read there. Windows differs in
//! what it keeps of a file: no owner, no time of its last change, and one
//! permission, that it is read-only. It takes either separator, and a program is
//! answered `/`. A path under a directory is found one name at a time on every
//! system. Unix finds each in the open directory of the one before it, whatever
//! its path has become. Windows finds it by its path, and the directories on the
//! way are held open so that none can be moved or replaced until the operation
//! is over. The directory of a `Dir` is held so until the program closes it.
//! A lock is the operating system's on each. That of Windows keeps out what
//! others read and write as well as their locks, and is let go of whole.
//!
//! A stream is read and written by one operation at a time, and another waits
//! for its turn. Nothing of a stream goes on when nobody reads it.
//!
//! What failed in the system is sorted in one place, `io_error` for a file or a
//! stream and `connection::parts` for the network, so one reason is one variant
//! of `io.Error` or of `net.Error` wherever it comes up. Windows has one code for
//! what Unix has several for, so its disk first looks at what is at the path
//! (`windows_codes`).
//!
//! `csv` and `xml` have one reader each, for a text that the program holds and
//! for one that comes over a `Reader`. The first is read in one call and is
//! pure. A place in an error is a line and a column in characters. An XML
//! document with a DOCTYPE is refused unless the program allows it, and then
//! nothing that it declares is read.
//!
//! A program is started, waited for and killed by one piece of code
//! (`processes`) over a module for each kind of system. Windows differs in what
//! it has of a signal, which is `SIGKILL` to one program: the others, and any to
//! a group, are `Unsupported`. A program that is killed there exits with the
//! code 1. A command is found on `PATH` by the endings in `PATHEXT`, and
//! [`command_file`] is that search for `nomi` itself.
//!
//! # The network
//!
//! `connection` is a connection, which a pipe in memory, a socket or a Unix
//! socket carries, and `sockets` dials and listens, over the standard
//! library's own sockets, whose options `socket2` sets. It takes those that a
//! service manager opened too, and `resolver` under it asks DNS for records. A
//! read or a write that cannot go on parks its task until `poller` says that
//! the socket is ready, and so does all that is built on one: TLS, HTTP and
//! WebSockets. What only waits by blocking (a name to look up, a connection to
//! open) runs on a thread of its own. Windows has Unix sockets for streams and
//! none for datagrams, and `poller/windows.rs` is what holds one there.
//!
//! `http1` reads and writes the messages of HTTP/1.1, from octets to octets;
//! `wire` has those a program reads and writes itself. `inbox` is what a
//! connection has sent and the body on its way. `server` takes requests off its
//! connections and `reply` frames what answers them; `client` follows
//! redirects, `pool` keeps its connections, `proxy` has the ones it goes
//! through, `flight` is one of its requests and `trace` what it tells of them.
//! `get` asks for a page over it for a caller that is no program. A host outside
//! ASCII is asked for in Punycode (`url::ascii_host`), which a module in
//! WebAssembly has no tables for: a request to one is an error there. `handshake`
//! opens a WebSocket and `websocket` carries its frames. A program has a URL's
//! parts and a header's value as Strings and a body as octets. So `url` and the
//! block of headers in `mime` hold text, and what is not UTF-8 fails where it is
//! read: the server answers it 400, and a client's call is an error. `http` has the
//! functions of `http/host` that open no connection, with `cookie` and the
//! `jar` a client keeps cookies in, `mime` for headers, `sniff` for what kind
//! of file octets are, `router` for which pattern takes a request, `content`
//! for a file with its ranges, `multipart` for a form in parts, held or on its
//! way, and `bodies` for a limit on one.
//!
//! `tls` is TLS over any of these connections, which makes a connection that
//! the rest uses like the others. rustls speaks it, `nomi_crypto::x509` reads
//! and checks the certificates, and the program's own functions run between two
//! records of a handshake. macOS and iOS are asked whether they trust a server.
//! A module in WebAssembly has no TLS.
//!
//! `http2` is HTTP/2, for `client` and `server` alike, over TLS where the two
//! ends agree on it and without where a program asks for that. The `h2` crate
//! speaks it, and is asked how far it is as everything else here is. Its
//! documentation lists its limits.
//!
//! What is refused or missing: the records of DNS on Windows, a socket that a
//! service manager opened there, and Multipath TCP.
//!
//! An engine without the feature `net`, which is on by default, has no sockets, no
//! TLS and no HTTP/2, and links none of the crates that are for them. It is as
//! one that is a module in WebAssembly: `sockets/none.rs`, `poller/none.rs` and
//! `tls/none.rs` take the place of what they are named for, so a program that
//! opens a connection is answered an error, and one that starts TLS stops.
//! `http2/none.rs` is for this engine alone. A connection in memory, and HTTP/1
//! over one, work in any. Programs that are started are no part of it: on Unix
//! they need no crate of their own.
//!
//! # The compiler
//!
//! `compiler` has the functions of `std::compiler` over a [`Compiler`], which
//! the process's binary registers with [`compile_with`] when it has one.
//!
//! # WebAssembly
//!
//! `wasm` has the functions of `wasm/host` over `nomi-wasm`, which compiles
//! and runs a module. The process's binary says where machine code is kept, with
//! [`keep_modules_in`]. An engine that is itself a module in WebAssembly has
//! none but on a page, where who drives the program runs the calls that are
//! [`pending_wasm`].
//!
//! # Locale files
//!
//! `locale_files` has `Locale.load`, for a program that a page runs. The page
//! fetches the file of a locale that the image is without, and what the file
//! holds joins the locale data that every other function here is given.
//!
//! # Handles
//!
//! A `Regex`, a `Dynamic`, a `Hasher`, a `bytes.Builder`, a `Reader`, a
//! `Writer`, a `File`, a `FileSystem`, a `Child`, a `Fake`, a connection, a
//! listener, a WebSocket, a router, a server and its requests, a client and
//! its responses, a cookie jar, a form and its parts, a WebAssembly module, its
//! instance and the memory of one, and what reads the records or the tokens of a
//! `Reader` are handles over a type of this crate
//! ([`nomi_rt::Opaque`]). The first two are values: they compare and hash by
//! their key.
//!
//! Hashes are keyed by [`nomi_rt::hash_key`], the one key of the process, so
//! `String.hash` answers what a Map hashes that String to.

// `files/ofd.rs` and `system/task.rs` alone allow it.
#![deny(unsafe_code)]
// What only a socket uses has no use in an engine without them. The one that has
// them is held to have no dead code.
#![cfg_attr(any(target_family = "wasm", not(feature = "net")), allow(dead_code))]

mod ask;
mod asked;
mod bodies;
mod builder;
mod bytes;
mod calendar;
mod canvas;
mod casing;
mod client;
mod compiler;
mod compress;
mod connection;
mod content;
mod cookie;
mod crypto;
mod csv;
mod digest;
mod duration;
mod dynamic;
mod encoding;
mod files;
mod flight;
mod get;
mod handshake;
mod hash;
mod html;
mod http;
mod http1;
#[cfg_attr(not(feature = "net"), path = "http2/none.rs")]
mod http2;
mod inbox;
mod incoming;
mod io_error;
mod jar;
mod json;
mod layout;
mod locale;
mod locale_files;
mod mail;
mod mime;
mod multipart;
mod path;
mod pattern;
#[cfg_attr(
    any(target_family = "wasm", not(feature = "net")),
    path = "poller/none.rs"
)]
mod poller;
mod pool;
mod processes;
mod proxy;
mod random;
mod regex;
mod reply;
mod router;
mod segment;
mod server;
mod sniff;
mod sockets;
mod streams;
mod system;
mod terminal;
#[rustfmt::skip]
mod tables;
#[cfg(test)]
mod testing;
mod text;
#[rustfmt::skip]
mod text_tables;
mod tls;
mod toml;
mod trace;
mod url;
mod value;
mod wasm;
mod websocket;
mod width;
mod wire;
mod writers;
mod xml;

use std::task::Waker;
use std::time::Duration;

use nomi_num::{float, math, trig, Decimal, Fault, Int};
use nomi_rt::{Bytes, Halt, Handle, Opaque, Shared, Value};
use nomi_text::ranges::{class, find_range};
use nomi_text::{codepoint, literal, normalize};
use nomi_zones::civil::{Date, Naive, Offset, Time};
use nomi_zones::DateTime;

pub use ask::{Ask, Ending, Outside, Wants};
pub use asked::Asked;
pub use canvas::{Controller, Display, Input, Screen, Shown};
pub use compiler::{can_compile, compile_with, Compiler, Diagnostic, Hover, Project, Runs, Texts};
pub use content::content_type;
pub use files::FileSystem;
pub use get::{get, Page};
pub use json::elements as json_elements;
pub use locale_files::LocaleFiles;
pub use nomi_locale::Data as Locales;
pub use nomi_phrase::Tables as PhraseTables;
pub use nomi_wasm::{answer_import, pending as pending_wasm};
#[cfg(not(target_family = "wasm"))]
pub use processes::command_file;
pub use processes::Fake as FakeProcesses;
pub use server::stop_with;
pub use streams::{standard_input_came, Buffer, Got, Reader};
pub use system::{arch, os, words};
pub use terminal::{
    columns, input_is_ready, is_colored, is_terminal, raw_mode, reopen,
    restore as restore_terminal, standard_input, suspend, unread, Held,
};
pub use wasm::keep_modules_in;
pub use width::width as display_width;
pub use writers::Standard;

use builder::Builder;
use calendar::{zoned_move, zoned_part};
use digest::Hasher;
use dynamic::Dynamic;
use regex::Pattern;
use value::{Arg, Locale, Outcome};
use writers::Writer;

/// A host function, by what it is given.
#[derive(Clone, Copy)]
pub enum HostFn {
    /// Its arguments alone.
    Pure(fn(&[Value]) -> Result<Value, Halt>),
    /// The program's locale data too.
    Localized(fn(&Locales, &[Value]) -> Result<Value, Halt>),
    /// Everything the program that calls it reaches.
    Acting(Acting),
}

pub(crate) type Acting = fn(&mut dyn Context, &[Value]) -> Result<Reply, Halt>;

/// What a host function comes to.
pub enum Reply {
    Value(Value),
    /// It goes on when it has what it waits for.
    Ask(Ask),
}

/// A file the program was compiled with.
pub struct Embedded {
    /// Its SHA-256 in hex.
    pub sum: nomi_rt::Str,
    /// What it holds, or why the engine does not have that.
    pub held: Result<Bytes, &'static str>,
}

/// What a host function reaches of the program that calls it.
pub trait Context {
    /// The locale data the program carries, with what it loaded.
    fn locales(&self) -> Result<&Locales, Halt>;

    /// The time, in nanoseconds since the start of 1970 in UTC.
    fn now(&self) -> i64;

    /// The file system the running call reaches.
    fn files(&self) -> Shared<FileSystem>;

    /// What answers the running call's starts of programs in the place of the
    /// operating system.
    fn processes(&self) -> Option<Shared<FakeProcesses>>;

    /// Stops the call that the engine gave this handle for ([`stop_with`]).
    fn stop(&mut self, call: &Handle);

    /// What the program draws on.
    fn display(&self) -> Option<Shared<Display>>;

    /// The files that `Locale.load` reads, in a run that a page drives.
    fn locale_files(&self) -> Option<Shared<LocaleFiles>> {
        None
    }

    /// The embedded file a handle names.
    fn embedded(&self, handle: usize) -> Option<Embedded>;

    /// The directory that the program's imports were found from, or "".
    fn root(&self) -> String;

    /// The program's own phrases and nouns.
    fn phrases(&self) -> &PhraseTables;

    /// Whether the task that runs was canceled.
    fn is_canceled(&self) -> bool;

    /// What ends a wait of the running task for something outside the program
    /// ([`Wants::Outside`]). A wake that comes before the wait ends that too.
    fn waker(&self) -> Waker;

    /// What tells of the end of the program. That of a caller which is no
    /// program never comes.
    fn ending(&self) -> Shared<Ending> {
        Shared::default()
    }

    /// Does this once. It may take without end, so the program's other tasks go
    /// on, and the program's end does not wait for it.
    fn away(&mut self, work: &mut dyn FnMut());

    /// How many tasks of the program go on, and how many it ever started.
    fn tasks(&self) -> (u64, u64);

    /// Whether standard input (0), output (1) or error (2) is a terminal, or
    /// `None` when the running call has something in its place, or the engine
    /// is given no file for it.
    fn terminal(&self, stream: i64) -> Option<bool>;

    fn write(&mut self, to: Standard, octets: &[u8]);

    /// The next line of standard input, without what ends it.
    fn read_line(&mut self) -> Result<Got, Halt>;

    /// Whether a read of standard input would answer at once, or does within
    /// this time.
    fn input_is_ready(&mut self, within: Duration) -> bool;

    /// Up to `max` bytes of standard input.
    fn read_chunk(&mut self, max: usize) -> Result<Got, Halt>;
}

impl HostFn {
    pub fn call(self, cx: &mut dyn Context, args: &[Value]) -> Result<Reply, Halt> {
        match self {
            HostFn::Pure(f) => f(args).map(Reply::Value),
            HostFn::Localized(f) => f(cx.locales()?, args).map(Reply::Value),
            HostFn::Acting(f) => f(cx, args),
        }
    }
}

/// The host function a call names, as std's image prints it.
pub fn find(name: &str) -> Option<HostFn> {
    let groups = [
        pure,
        locale::pure,
        system::pure,
        terminal::pure,
        crypto::pure,
        compress::pure,
    ];
    let pure = groups.into_iter().find_map(|pure| pure(name));
    let localized = || locale::localized(name).map(HostFn::Localized);
    let acting = || acting(name).map(HostFn::Acting);
    pure.map(HostFn::Pure).or_else(localized).or_else(acting)
}

fn acting(name: &str) -> Option<Acting> {
    if name == "instant.Instant.now" {
        return Some(|cx, _| {
            let now = value::distinct("instant.Instant", Value::Int(cx.now().into()));
            Ok(Reply::Value(now))
        });
    }
    if name == "phrase/format.load_raw" {
        return Some(|cx, a| {
            let read = two(a, |text, Locale(tag)| {
                let locales = cx.locales()?;
                Ok::<_, Halt>(nomi_phrase::load_raw(locales, cx.phrases(), text, tag))
            });
            read.map(Reply::Value)
        });
    }
    if let "embed/host.read" | "embed/host.sum" = name {
        return Some(match name {
            "embed/host.read" => |cx, a| embedded(cx, a, true),
            _ => |cx, a| embedded(cx, a, false),
        });
    }
    let groups = [
        streams::acting,
        files::acting,
        random::acting,
        processes::acting,
        system::acting,
        terminal::acting,
        csv::acting,
        xml::acting,
        canvas::acting,
        locale_files::acting,
        compiler::acting,
        bodies::acting,
        connection::acting,
        tls::acting,
        sockets::acting,
        websocket::acting,
        server::acting,
        client::acting,
        jar::acting,
        multipart::acting,
        trace::acting,
        wire::acting,
        crypto::acting,
        compress::acting,
        wasm::acting,
    ];
    groups.into_iter().find_map(|acting| acting(name))
}

/// What an embedded file holds, or its SHA-256.
fn embedded(cx: &mut dyn Context, a: &[Value], contents: bool) -> Result<Reply, Halt> {
    let (handle, path) = (argument::<&Int>(a, 0)?, argument::<&str>(a, 1)?);
    let failed = |why: &str| {
        let path = nomi_text::quote::quote(path.as_bytes());
        fault(format!("embedded file {path}: {why}"))
    };
    let known = usize::try_from(handle.saturated()).ok();
    let file = known.and_then(|handle| cx.embedded(handle));
    let file = file.ok_or_else(|| failed(&format!("no such handle {handle}")))?;
    Ok(Reply::Value(match contents {
        true => Value::Bytes(file.held.map_err(failed)?),
        false => Value::String(file.sum),
    }))
}

type Pure = fn(&[Value]) -> Result<Value, Halt>;

fn pure(name: &str) -> Option<Pure> {
    let host: Pure = match name {
        "strings.String.contained_in?" => |a| two(a, |needle: &str, s: &str| s.contains(needle)),
        "strings.String.prefix_of?" => |a| two(a, |prefix: &str, s: &str| s.starts_with(prefix)),
        "strings.String.suffix_of?" => |a| two(a, |suffix: &str, s: &str| s.ends_with(suffix)),
        "strings.String.find_all_in" => |a| two(a, text::find_all),
        "strings.String.uppercase" => |a| one(a, text::uppercase),
        "strings.String.lowercase" => |a| one(a, text::lowercase),
        "strings.String.upper?" => |a| one(a, |s| text::all_cased(s, codepoint::is_upper)),
        "strings.String.lower?" => |a| one(a, |s| text::all_cased(s, codepoint::is_lower)),
        "strings.String.replace_in" => |a| three(a, |old: &str, s: &str, new| s.replace(old, new)),
        "strings.String.trim" => |a| one(a, str::trim),
        "strings.String.hash" => |a| one(a, |s: &str| hash::octets(s.as_bytes())),
        "strings.string_compare" => |a| two(a, |s: &str, t| s.cmp(t) as i64),
        "strings.String.to_int" => |a| one(a, Int::parse_trimmed),
        "strings.String.to_float" => |a| one(a, float::parse_float),
        "strings.String.to_decimal" => |a| one(a, Decimal::parse),
        "strings.String.split_in" => |a| two(a, text::split),
        "strings.String.words" => |a| one(a, |s: &str| s.split_whitespace().collect::<Vec<_>>()),
        "strings.String.lines" => |a| one(a, |s: &str| s.lines().collect::<Vec<_>>()),
        "strings.String.word_segments" => |a| one(a, segment::words),
        "strings.String.sentences" => |a| one(a, segment::sentences),
        "strings.String.display_width" => |a| one(a, width::width),
        "strings.String.wrap" => |a| two(a, segment::wrap),
        "strings.String.length" => |a| one(a, text::length_of),
        "strings.String.slice" => |a| three(a, text::slice),
        "strings.String.reverse" => |a| one(a, text::reverse),
        "strings.String.to_bytes" => |a| one(a, |s: &str| Bytes::from(s.as_bytes())),
        "strings.String.to_codepoints" => |a| one(a, |s: &str| s.chars().collect::<Vec<_>>()),
        "strings.String.repeat" => |a| two(a, text::repeat),
        "strings.String.normalize" => |a| two(a, normalize::normalize),
        "strings.String.to_literal" => |a| one(a, |s: &str| literal::string_literal(s.as_bytes())),

        "int.Int.to_byte" => |a| one(a, |n: &Int| u8::try_from(n.as_i64()?).ok()),
        "int.Int.to_codepoint" => |a| one(a, |n: &Int| codepoint::from_int(n.saturated())),
        "int.Int.to_string" => |a| one(a, Int::to_string),
        "int.Int.to_float" => |a| one(a, Int::to_f64),
        "int.Int.to_decimal" => |a| one(a, |n: &Int| Decimal::new(n.clone(), 0)),
        "int.Int.wrapping_add" => |a| two(a, Int::wrapping_add),
        "int.Int.wrapping_sub" => |a| two(a, Int::wrapping_sub),
        "int.Int.wrapping_mul" => |a| two(a, Int::wrapping_mul),
        "int.Int.wrapping_add_32" => |a| two(a, Int::wrapping_add_32),
        "int.Int.wrapping_sub_32" => |a| two(a, Int::wrapping_sub_32),
        "int.Int.wrapping_mul_32" => |a| two(a, Int::wrapping_mul_32),
        "int.Int.rotate_left_32" => |a| two(a, Int::rotate_left_32),
        "int.Int.rotate_left_64" => |a| two(a, Int::rotate_left_64),
        "int.Int.leading_zeros_32" => |a| one(a, Int::leading_zeros_32),
        "int.Int.leading_zeros_64" => |a| one(a, Int::leading_zeros_64),
        "int.Int.trailing_zeros_32" => |a| one(a, Int::trailing_zeros_32),
        "int.Int.trailing_zeros_64" => |a| one(a, Int::trailing_zeros_64),
        "int.Int.swap_bytes_16" => |a| one(a, Int::swap_bytes_16),
        "int.Int.swap_bytes_32" => |a| one(a, Int::swap_bytes_32),
        "int.Int.swap_bytes_64" => |a| one(a, Int::swap_bytes_64),
        "int.Int.wrap_signed" => |a| two(a, Int::wrap_signed),
        "int.Int.bit_count" => |a| one(a, Int::bit_count),
        "int.Int.bit_length" => |a| one(a, Int::bit_length),
        "int.Int.pow" => |a| two(a, Int::pow),
        "int.Int.sqrt" => |a| one(a, Int::sqrt),
        "int.Int.gcd" => |a| two(a, Int::gcd),
        "int.Int.lcm" => |a| two(a, Int::lcm),
        "int.int_to_digits" => |a| two(a, Int::to_digits),
        "int.int_from_digits" => |a| two(a, int_from_digits),

        "float.Float.to_string" => |a| one(a, float::format_float),
        "float.Float.nan" => |a| none(a, float::NAN),
        "float.Float.positive_infinity" => |a| none(a, f64::INFINITY),
        "float.Float.negative_infinity" => |a| none(a, f64::NEG_INFINITY),
        "float.Float.nan?" => |a| one(a, f64::is_nan),
        "float.float_round" => |a| three(a, float::round),
        "float.Float.floor" => |a| one(a, f64::floor),
        "float.Float.ceil" => |a| one(a, f64::ceil),
        "float.Float.trunc" => |a| one(a, f64::trunc),
        "float.Float.to_int" => |a| one(a, float::to_int),
        "float.Float.to_decimal" => |a| three(a, Decimal::from_f64),
        "float.Float.to_bits" => |a| one(a, |x: f64| x.to_bits() as i64),
        "float.Float.from_bits" => |a| one(a, float::from_bits),
        "float.Float.to_bits_32" => |a| one(a, float::to_bits_32),
        "float.Float.from_bits_32" => |a| one(a, float::from_bits_32),
        "float.Float.sqrt" => |a| one(a, math::sqrt),
        "float.Float.exp" => |a| one(a, math::exp),
        "float.Float.log" => |a| one(a, math::log),
        "float.Float.log2" => |a| one(a, math::log2),
        "float.Float.log10" => |a| one(a, math::log10),
        "float.Float.pow" => |a| two(a, math::pow),
        "float.Float.hypot" => |a| two(a, math::hypot),

        "decimal.Decimal.to_string" => |a| one(a, Decimal::to_string),
        "decimal.Decimal.equal?" => |a| two(a, Decimal::equals),
        "decimal.Decimal.hash" => |a| one(a, hash::decimal),
        "decimal.Decimal.compare" => |a| two(a, Decimal::compare),
        "decimal.Decimal.to_int" => |a| one(a, Decimal::to_int),
        "decimal.Decimal.to_float" => |a| one(a, Decimal::to_f64),
        "decimal.Decimal.divide" => |a| four(a, Decimal::divide),
        "decimal.Decimal.divide_exact" => |a| two(a, Decimal::divide_exact),
        "decimal.Decimal.round" => |a| three(a, Decimal::round),
        "decimal.Decimal.round_exact" => |a| two(a, Decimal::round_exact),
        "decimal.Decimal.pow" => |a| two(a, Decimal::pow),
        "decimal.Decimal.sqrt" => |a| three(a, Decimal::sqrt),
        "decimal.Decimal.sqrt_exact" => |a| two(a, Decimal::sqrt_exact),
        "decimal.Decimal.normalize" => |a| one(a, Decimal::normalize),
        "decimal.Decimal.scale" => |a| one(a, |d: &Decimal| i64::from(d.scale())),

        "code_points.Codepoint.to_string" => |a| one(a, String::from as fn(char) -> String),
        "code_points.Codepoint.letter?" => |a| one(a, codepoint::is_letter),
        "code_points.Codepoint.whitespace?" => |a| one(a, codepoint::is_white_space),
        "code_points.Codepoint.upper?" => |a| one(a, codepoint::is_upper),
        "code_points.Codepoint.lower?" => |a| one(a, codepoint::is_lower),
        "code_points.Codepoint.title?" => |a| one(a, codepoint::is_title),
        "code_points.Codepoint.mark?" => |a| one(a, codepoint::is_mark),
        "code_points.Codepoint.number?" => |a| one(a, codepoint::is_number),
        "code_points.Codepoint.punctuation?" => |a| one(a, codepoint::is_punctuation),
        "code_points.Codepoint.symbol?" => |a| one(a, codepoint::is_symbol),
        "code_points.Codepoint.separator?" => |a| one(a, codepoint::is_separator),
        "code_points.Codepoint.control?" => |a| one(a, codepoint::is_control),

        "bytes.Byte.to_int" => |a| one(a, |b: u8| i64::from(b)),
        "bytes.Byte.wrapping_shift_left" => |a| two(a, bytes::shift_left),
        "bytes.Byte.wrapping_shift_right" => |a| two(a, bytes::shift_right),
        "bytes.Bytes.length" => |a| one(a, <[u8]>::len),
        "bytes.Bytes.get" => |a| two(a, bytes::get),
        "bytes.Bytes.slice" => |a| three(a, bytes::slice),
        "bytes.Bytes.concat" => |a| two(a, bytes::concat),
        "bytes.Bytes.concat_all" => |a| one(a, bytes::concat_all),
        "bytes.Bytes.to_list" => |a| one(a, <[u8]>::to_vec),
        "bytes.Bytes.from_list" => |a| one(a, bytes::from_list),
        "bytes.Bytes.to_string" => |a| one(a, bytes::to_string),
        "bytes.Bytes.to_string_lossy" => {
            |a| one(a, |data| String::from_utf8_lossy(data).into_owned())
        }
        "bytes.Bytes.valid_utf8_length" => |a| one(a, bytes::valid_length),
        "bytes.Bytes.code_point_at" => |a| two(a, bytes::code_point_at),
        "bytes.Bytes.hash" => |a| one(a, hash::octets),
        "bytes.bytes_compare" => |a| two(a, |s: &[u8], t| s.cmp(t) as i64),
        "bytes.Bytes.contains?" => |a| two(a, |data: &[u8], b: u8| data.contains(&b)),
        "bytes.Bytes.contains_bytes?" => |a| two(a, bytes::contains),
        "bytes.Bytes.starts_with?" => {
            |a| two(a, |data: &[u8], prefix: &[u8]| data.starts_with(prefix))
        }
        "bytes.Bytes.ends_with?" => |a| two(a, |data: &[u8], suffix: &[u8]| data.ends_with(suffix)),
        "bytes.index_of_from" => |a| four(a, bytes::index_of),
        "bytes.index_of_byte_from" => |a| four(a, bytes::index_of_byte),
        "bytes.index_of_any_from" => |a| four(a, bytes::index_of_any),
        "bytes.index_of_none_from" => |a| four(a, bytes::index_of_none),
        "bytes.Bytes.last_index_of" => |a| two(a, bytes::last_index_of),
        "bytes.Bytes.last_index_of_byte" => |a| two(a, bytes::last_index_of_byte),
        "bytes.Bytes.last_index_of_any" => |a| two(a, bytes::last_index_of_any),
        "bytes.Bytes.last_index_of_none" => |a| two(a, bytes::last_index_of_none),
        "bytes.Bytes.split" => |a| two(a, bytes::split),
        "bytes.Bytes.count" => |a| two(a, bytes::count),
        "bytes.Bytes.xor" => |a| two(a, bytes::xor),
        "bytes.Bytes.xor_repeating" => |a| two(a, bytes::xor_repeating),
        "bytes.Bytes.uvarint_at" => |a| two(a, bytes::uvarint_at),
        "bytes.Bytes.varint_at" => |a| two(a, bytes::varint_at),
        "bytes.Bytes.fill" => |a| two(a, bytes::fill),
        "bytes.Bytes.reverse" => |a| one(a, bytes::reverse),
        "bytes.Bytes.uint8_at" => |a| {
            two(a, |d, at| {
                bytes::read::<1, _, i64>(d, at, u8::from_be_bytes)
            })
        },
        "bytes.Bytes.int8_at" => |a| {
            two(a, |d, at| {
                bytes::read::<1, _, i64>(d, at, i8::from_be_bytes)
            })
        },
        "bytes.Bytes.uint16_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<2, _, i64>(d, at, u16::from_be_bytes)
            })
        },
        "bytes.Bytes.uint16_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<2, _, i64>(d, at, u16::from_le_bytes)
            })
        },
        "bytes.Bytes.int16_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<2, _, i64>(d, at, i16::from_be_bytes)
            })
        },
        "bytes.Bytes.int16_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<2, _, i64>(d, at, i16::from_le_bytes)
            })
        },
        "bytes.Bytes.uint32_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, i64>(d, at, u32::from_be_bytes)
            })
        },
        "bytes.Bytes.uint32_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, i64>(d, at, u32::from_le_bytes)
            })
        },
        "bytes.Bytes.int32_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, i64>(d, at, i32::from_be_bytes)
            })
        },
        "bytes.Bytes.int32_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, i64>(d, at, i32::from_le_bytes)
            })
        },
        "bytes.Bytes.uint64_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, Int>(d, at, u64::from_be_bytes)
            })
        },
        "bytes.Bytes.uint64_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, Int>(d, at, u64::from_le_bytes)
            })
        },
        "bytes.Bytes.int64_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, i64>(d, at, i64::from_be_bytes)
            })
        },
        "bytes.Bytes.int64_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, i64>(d, at, i64::from_le_bytes)
            })
        },
        "bytes.Bytes.float32_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, f64>(d, at, f32::from_be_bytes)
            })
        },
        "bytes.Bytes.float32_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<4, _, f64>(d, at, f32::from_le_bytes)
            })
        },
        "bytes.Bytes.float64_be_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, f64>(d, at, f64::from_be_bytes)
            })
        },
        "bytes.Bytes.float64_le_at" => |a| {
            two(a, |d, at| {
                bytes::read::<8, _, f64>(d, at, f64::from_le_bytes)
            })
        },

        "duration.render_nanos" => |a| one(a, duration::render),

        "angle.sine" => |a| one(a, trig::sin),
        "angle.cosine" => |a| one(a, trig::cos),
        "angle.tangent" => |a| one(a, trig::tan),
        "angle.arcsine" => |a| one(a, trig::asin),
        "angle.arccosine" => |a| one(a, trig::acos),
        "angle.arctangent" => |a| one(a, trig::atan),
        "angle.arctangent2" => |a| two(a, trig::atan2),

        "Date.days_between" => |a| two(a, calendar::days_between),
        "Date.to_string" => |a| one(a, |d: Date| d.to_string()),
        "Time.to_string" => |a| one(a, |t: Time| t.to_string()),
        "NaiveDateTime.to_string" => |a| one(a, |n: Naive| n.to_string()),
        "NaiveDateTime.to_date" => |a| one(a, |n: Naive| n.date),
        "NaiveDateTime.to_time" => |a| one(a, |n: Naive| n.time),
        "OffsetDateTime.to_string" => |a| one(a, |o: Offset| o.to_string()),
        "OffsetDateTime.to_naive" => |a| one(a, |o: Offset| o.wall()),
        "OffsetDateTime.year" => |a| one(a, |o: Offset| o.wall().date.year),
        "OffsetDateTime.month" => |a| one(a, |o: Offset| o.wall().date.month),
        "OffsetDateTime.day" => |a| one(a, |o: Offset| o.wall().date.day),
        "OffsetDateTime.hour" => |a| one(a, |o: Offset| o.wall().time.hour),
        "OffsetDateTime.minute" => |a| one(a, |o: Offset| o.wall().time.minute),
        "OffsetDateTime.second" => |a| one(a, |o: Offset| o.wall().time.second),
        "OffsetDateTime.nanosecond" => |a| one(a, |o: Offset| o.wall().time.nanosecond),
        "DateTime.to_string" => |a| one(a, |d: DateTime| d.to_string()),
        "DateTime.to_offset" => |a| one(a, |d: DateTime| d.to_offset()),
        "DateTime.year" => |a| one(a, |d| zoned_part(d, |wall| wall.date.year)),
        "DateTime.month" => |a| one(a, |d| zoned_part(d, |wall| wall.date.month)),
        "DateTime.day" => |a| one(a, |d| zoned_part(d, |wall| wall.date.day)),
        "DateTime.hour" => |a| one(a, |d| zoned_part(d, |wall| wall.time.hour)),
        "DateTime.minute" => |a| one(a, |d| zoned_part(d, |wall| wall.time.minute)),
        "DateTime.second" => |a| one(a, |d| zoned_part(d, |wall| wall.time.second)),
        "DateTime.nanosecond" => |a| one(a, |d| zoned_part(d, |wall| wall.time.nanosecond)),
        "calendar.date_new_raw" => |a| three(a, calendar::new_date),
        "calendar.date_parse_raw" => |a| one(a, calendar::parse_date),
        "calendar.date_parse_pattern" => |a| two(a, pattern::read_date),
        "calendar.date_add_years" => |a| two(a, calendar::date_add_years),
        "calendar.date_add_months" => |a| two(a, calendar::date_add_months),
        "calendar.date_add_days" => |a| two(a, calendar::date_add_days),
        "calendar.time_parse_raw" => |a| one(a, calendar::parse_time),
        "calendar.time_parse_pattern" => |a| two(a, pattern::read_time),
        "calendar.time_add_nanos" => |a| two(a, calendar::time_add_nanos),
        "calendar.naive_new_exact_raw" => |a| all(a, calendar::new_naive),
        "calendar.naive_parse_raw" => |a| one(a, calendar::parse_naive),
        "calendar.naive_parse_pattern" => |a| two(a, pattern::read_naive),
        "calendar.naive_between_nanos" => |a| two(a, calendar::naive_between),
        "calendar.naive_add_years" => |a| two(a, calendar::naive_add_years),
        "calendar.naive_add_months" => |a| two(a, calendar::naive_add_months),
        "calendar.naive_add_days" => |a| two(a, calendar::naive_add_days),
        "calendar.naive_add_nanos" => |a| two(a, calendar::naive_add_nanos),
        "calendar.offset_parse_raw" => |a| one(a, calendar::parse_offset),
        "calendar.offset_with_offset_raw" => |a| two(a, calendar::with_offset),
        "calendar.offset_from_instant_nanos" => |a| two(a, calendar::from_instant),
        "calendar.offset_add_years" => |a| two(a, calendar::offset_add_years),
        "calendar.offset_add_months" => |a| two(a, calendar::offset_add_months),
        "calendar.offset_add_nanos" => |a| two(a, calendar::offset_add_nanos),
        "calendar.zoned_add_nanos" => |a| two(a, calendar::zoned_add_nanos),
        "calendar.zoned_add_years" => |a| two(a, |d, n| zoned_move(d, n, DateTime::add_years)),
        "calendar.zoned_add_months" => |a| two(a, |d, n| zoned_move(d, n, DateTime::add_months)),
        "calendar.zoned_add_days" => |a| two(a, |d, n| zoned_move(d, n, DateTime::add_days)),
        "calendar.zoned_add_hours" => |a| two(a, |d, n| zoned_move(d, n, DateTime::add_hours)),
        "calendar.zoned_add_minutes" => |a| two(a, |d, n| zoned_move(d, n, DateTime::add_minutes)),
        "calendar.zoned_add_seconds" => |a| two(a, |d, n| zoned_move(d, n, DateTime::add_seconds)),
        "calendar.zoned_add_milliseconds" => {
            |a| two(a, |d, n| zoned_move(d, n, DateTime::add_milliseconds))
        }
        "calendar.zoned_add_microseconds" => {
            |a| two(a, |d, n| zoned_move(d, n, DateTime::add_microseconds))
        }
        "calendar.zoned_add_nanoseconds" => {
            |a| two(a, |d, n| zoned_move(d, n, DateTime::add_nanoseconds))
        }
        "calendar.zoned_offset_nanos" => |a| one(a, |d: DateTime| d.offset_nanos()),
        "calendar.zoned_in_zone_raw" => |a| three(a, calendar::zoned_in_zone),
        "calendar.zoned_from_instant_in_raw" => |a| two(a, calendar::zoned_from_instant),
        "calendar.zoned_with_zone_raw" => |a| two(a, calendar::zoned_with_zone),
        "calendar.zoned_parse_raw" => |a| one(a, calendar::zoned_parse),
        "calendar.civil_format_pattern" => |a| three(a, pattern::write),
        "calendar.pattern_check" => |a| two(a, pattern::check_pattern),
        "calendar.fields_check" => |a| two(a, pattern::check_skeleton),

        "json.Json.decode" => |a| one(a, json::decode),
        "json.Json.encode" => |a| one(a, json::encode),

        "io.standard_input" => |a| none(a, Reader::standard()),
        "io.standard_output" => |a| none(a, Writer::standard(Standard::Output)),
        "io.standard_error" => |a| none(a, Writer::standard(Standard::Error)),
        "io.memory_writer" => |a| none(a, Writer::memory()),
        "io.collected" => |a| one(a, |w: Shared<Writer>| w.collected()),
        "io.Reader.from_bytes" => |a| one(a, |octets: &[u8]| Reader::held("<bytes>", octets)),
        "io.Reader.from_text" => |a| one(a, |text: &str| Reader::held("<text>", text.as_bytes())),
        "io.Reader.from_fn" => |a| one(a, |next: &Value| Reader::pulled("<fn>", next.clone())),
        "io.Writer.discard" => |a| one(a, |w: Shared<Writer>| w.discard()),

        "random.between_state" => |a| three(a, random::between),
        "random.unit_float_state" => |a| one(a, random::unit_float),

        "currency.currency_code_of" => |a| {
            one(a, |s: &str| {
                s.split(':').next().unwrap_or_default().to_owned()
            })
        },

        "url/host.escape_query" => |a| one(a, url::escape_query),
        "url/host.unescape_query" => |a| one(a, url::unescape_query),
        "url/host.escape_path_segment" => |a| one(a, url::escape_segment),
        "url/host.unescape_path_segment" => |a| one(a, url::unescape_segment),
        "url/host.escape_fragment" => |a| one(a, url::escape_fragment),
        "url/host.parse_parts" => |a| two(a, url::parse),
        "url/host.format_parts" => |a| one(a, url::format),
        "url/host.redacted_parts" => |a| one(a, url::redacted),
        "url/host.escaped_path_parts" => |a| one(a, url::escaped_path),
        "url/host.escaped_fragment_parts" => |a| one(a, url::escaped_fragment),
        "url/host.request_uri_parts" => |a| one(a, url::request_uri),
        "url/host.hostname_parts" => |a| one(a, url::hostname),
        "url/host.port_parts" => |a| one(a, url::port),
        "url/host.resolve_parts" => |a| two(a, url::resolve),
        "url/host.join_path_parts" => |a| two(a, url::join),
        "url/host.query_pairs" => |a| one(a, url::query_pairs),
        "url/host.query_error" => |a| one(a, url::query_error),
        "url/host.query_encode" => |a| one(a, url::query_encode),

        "iter.as_count" => |a| one(a, Int::clone),
        "averageable.int_ratio_to_float" => |a| two(a, float::int_ratio),
        "testing.last_or" => |a| two(a, last_or),

        "String.capitalize" => |a| one(a, |s: &str| casing::capitalize(s, casing::NO_LOCALE)),
        "String.capitalize_in" => |a| two(a, casing::capitalize),
        "String.fold_case" => |a| one(a, casing::fold),
        "String.lowercase_in" => |a| two(a, casing::lowercase),
        "String.uppercase_in" => |a| two(a, casing::uppercase),
        "String.snake_case" => |a| one(a, |s: &str| casing::lowercase_words(s, "_")),
        "String.kebab_case" => |a| one(a, |s: &str| casing::lowercase_words(s, "-")),
        "String.pascal_case" => |a| one(a, casing::pascal),
        "String.camel_case" => |a| one(a, casing::camel),

        "base64.standard" => |a| two(a, encoding::base64_encode),
        "base64.decode" => |a| one(a, |s: &str| encoding::base64_decode(s.as_bytes())),
        "base64.decode_bytes" => |a| one(a, encoding::base64_decode),
        "base64.url_safe" => |a| two(a, encoding::base64_encode_url),
        "base64.decode_url" => |a| one(a, |s: &str| encoding::base64_decode_url(s.as_bytes())),
        "base64.decode_url_bytes" => |a| one(a, encoding::base64_decode_url),
        "hex.encode" => |a| one(a, encoding::hex_encode),
        "hex.decode" => |a| one(a, |s: &str| encoding::hex_decode(s.as_bytes())),
        "hex.decode_bytes" => |a| one(a, encoding::hex_decode),

        "path/host.clean" => |a| one(a, path::clean),
        "path/host.join" => |a| one(a, path::join),
        "path/host.base" => |a| one(a, path::base),
        "path/host.dir" => |a| one(a, path::dir),

        "html/host.escape" => |a| one(a, html::escape),
        "html/host.filter_url" => |a| one(a, html::filter_url),
        "html/host.escape_url_path" => {
            |a| one(a, |s: &str| url::escape_segment(s).replace(':', "%3A"))
        }
        "html/host.unescape_references" => |a| one(a, html::unescape),
        "html/host.named_reference" => |a| one(a, html::named_reference),

        "http/host.canonical_key" => |a| one(a, http::canonical_key),
        "http/host.status_text" => |a| one(a, |code: &Int| http::status_text(code.saturated())),
        "http/host.headers_wire" => |a| two(a, http::headers_wire),
        "http/host.parse_http_version" => |a| one(a, http::version),
        "http/host.basic_auth" => |a| one(a, http::basic_auth),
        "http/host.add_cookie" => |a| two(a, cookie::add),
        "http/host.cross_origin_check" => |a| four(a, http::cross_origin),
        "http/host.cipher_suites" => |a| one(a, http::cipher_suites),
        "http/host.cipher_suite_name" => |a| one(a, http::cipher_suite_name),
        "http/host.split_host_port" => |a| one(a, http::split_host_port),
        "http/host.join_host_port" => |a| two(a, http::join_host_port),
        "http/host.ws_accept_key" => |a| one(a, http::ws_accept_key),
        "http/host.ws_valid_key?" => |a| one(a, http::ws_valid_key),
        "http/host.ws_deflate_response" => |a| one(a, http::ws_deflate_response),
        "http/host.parse_multipart" => |a| two(a, multipart::parse),
        "http/host.encode_multipart" => |a| one(a, http::encode_multipart),
        "http/host.file_content_disposition" => |a| two(a, http::file_disposition),
        "http/host.detect_content_type" => |a| one(a, sniff::content_type),
        "http/host.check_pattern" => |a| one(a, router::check_pattern),
        "http/host.new_mux" => |a| one(a, router::new),
        "http/host.route" => |a| {
            four(a, |mux: Shared<router::Mux>, method, host, target| {
                mux.route(method, host, target)
            })
        },
        "http/host.answer_redirect" => |a| five(a, http::answer_redirect),
        "http/host.answer_content" => |a| seven(a, content::answer),
        "http/host.format_time" => |a| one(a, http::format_time),
        "http/host.parse_time" => |a| one(a, http::parse_time),
        "http/host.cookie_text" => |a| one(a, cookie::text),
        "http/host.cookie_valid" => |a| one(a, cookie::check),
        "http/host.parse_cookie" => |a| one(a, cookie::parse),
        "http/host.parse_set_cookie" => |a| one(a, cookie::parse_set),

        "csv/host.decode" => |a| six(a, csv::decode),
        "csv/host.encode" => |a| three(a, csv::encode),

        "mail/host.quoted_printable" => |a| one(a, mail::quoted_printable),
        "mail/host.date" => |a| one(a, mail::date),

        "xml/host.decode" => |a| two(a, xml::decode),
        "xml/host.escape_text" => |a| one(a, xml::escape_text),
        "xml/host.escape_attribute" => |a| one(a, xml::escape_attribute),
        "xml/host.name?" => |a| one(a, xml::is_name),

        "toml/host.check" => |a| one(a, toml::check),
        "toml/host.build" => |a| two(a, toml::build),
        "toml/host.quote" => |a| one(a, toml::quote),
        "toml/host.float" => |a| one(a, toml::float),
        "toml/host.decode" => |a| one(a, toml::decode),

        "hash.digest_by" => |a| two(a, digest::digest),
        "hash.hmac_by" => |a| three(a, digest::hmac),
        "hash.hkdf_by" => |a| five(a, digest::hkdf),
        "hash.hkdf_extract_by" => |a| three(a, digest::hkdf_extract),
        "hash.hkdf_expand_by" => |a| four(a, digest::hkdf_expand),
        "hash.pbkdf2_sha256" => |a| four(a, digest::pbkdf2_sha256),
        "hash.equal_in_constant_time?" => |a| two(a, digest::equal_in_constant_time),
        "checksum.crc32_update" => |a| two(a, digest::crc32),
        "checksum.adler32_update" => |a| two(a, digest::adler32),
        "checksum.crc32c_update" => |a| two(a, digest::crc32c),
        "checksum.crc64_iso_update" => |a| two(a, digest::crc64::<{ digest::ISO }>),
        "checksum.crc64_ecma_update" => |a| two(a, digest::crc64::<{ digest::ECMA }>),
        "checksum.fnv1a_32_update" => |a| two(a, digest::fnv1a_32),
        "checksum.fnv1a_64_update" => |a| two(a, digest::fnv1a_64),
        "hash.shake128" => |a| {
            two(a, |data: &[u8], n: &Int| {
                digest::shake::<sha3::Shake128>("hash.shake128", data, n)
            })
        },
        "hash.shake256" => |a| {
            two(a, |data: &[u8], n: &Int| {
                digest::shake::<sha3::Shake256>("hash.shake256", data, n)
            })
        },
        "hash.hasher_new" => |a| one(a, digest::hasher),
        "hash.hasher_new_hmac" => |a| two(a, digest::hmac_hasher),
        "hash.Hasher.update" => |a| two(a, |h: Shared<Hasher>, chunk: &[u8]| h.update(chunk)),
        "hash.Hasher.finish" => |a| one(a, |h: Shared<Hasher>| h.finish()),

        "bytes.builder_new" => |a| one(a, builder::new),
        "bytes.Builder.length" => |a| one(a, |b: Shared<Builder>| b.len()),
        "bytes.Builder.to_bytes" => |a| one(a, |b: Shared<Builder>| b.to_bytes()),
        "bytes.Builder.push" => |a| two(a, |b: Shared<Builder>, x: u8| b.push(&[x])),
        "bytes.Builder.push_bytes" => |a| two(a, |b: Shared<Builder>, data: &[u8]| b.push(data)),
        "bytes.Builder.push_string" => {
            |a| two(a, |b: Shared<Builder>, text: &str| b.push(text.as_bytes()))
        }
        "bytes.Builder.push_int8" => {
            |a| two(a, |b: Shared<Builder>, n: &Int| b.push_big(n.low64(), 1))
        }
        "bytes.Builder.push_int16_be" => {
            |a| two(a, |b: Shared<Builder>, n: &Int| b.push_big(n.low64(), 2))
        }
        "bytes.Builder.push_int16_le" => {
            |a| two(a, |b: Shared<Builder>, n: &Int| b.push_little(n.low64(), 2))
        }
        "bytes.Builder.push_int32_be" => {
            |a| two(a, |b: Shared<Builder>, n: &Int| b.push_big(n.low64(), 4))
        }
        "bytes.Builder.push_int32_le" => {
            |a| two(a, |b: Shared<Builder>, n: &Int| b.push_little(n.low64(), 4))
        }
        "bytes.Builder.push_int64_be" => {
            |a| two(a, |b: Shared<Builder>, n: &Int| b.push_big(n.low64(), 8))
        }
        "bytes.Builder.push_int64_le" => {
            |a| two(a, |b: Shared<Builder>, n: &Int| b.push_little(n.low64(), 8))
        }
        "bytes.Builder.push_float32_be" => |a| {
            two(a, |b: Shared<Builder>, x: f64| {
                b.push_big(float::to_bits_32(x) as u64, 4)
            })
        },
        "bytes.Builder.push_float32_le" => |a| {
            two(a, |b: Shared<Builder>, x: f64| {
                b.push_little(float::to_bits_32(x) as u64, 4)
            })
        },
        "bytes.Builder.push_float64_be" => {
            |a| two(a, |b: Shared<Builder>, x: f64| b.push_big(x.to_bits(), 8))
        }
        "bytes.Builder.push_float64_le" => |a| {
            two(a, |b: Shared<Builder>, x: f64| {
                b.push_little(x.to_bits(), 8)
            })
        },
        "bytes.Builder.push_uvarint" => |a| two(a, |b: Shared<Builder>, n: &Int| b.push_uvarint(n)),
        "bytes.Builder.push_varint" => |a| two(a, |b: Shared<Builder>, n: &Int| b.push_varint(n)),

        "Regex.compile" => |a| one(a, regex::compile),
        "Regex.pattern" => |a| one(a, |re: Shared<Pattern>| re.0.pattern().to_owned()),
        "Regex.contained_in?" => |a| two(a, |re: Shared<Pattern>, s: &str| re.0.contained_in(s)),
        "Regex.prefix_of?" => |a| two(a, |re: Shared<Pattern>, s: &str| re.0.prefix_of(s)),
        "Regex.suffix_of?" => |a| {
            two(a, |re: Shared<Pattern>, s: &str| {
                re.0.suffix_of(s).map_err(fault)
            })
        },
        "Regex.find_in" => |a| two(a, |re: Shared<Pattern>, s| re.0.find_in(s)),
        "Regex.find_all_in" => |a| two(a, |re: Shared<Pattern>, s| re.0.find_all_in(s)),
        "Regex.split_in" => |a| two(a, |re: Shared<Pattern>, s| re.0.split_in(s)),
        "Regex.replace_in" => |a| {
            three(a, |re: Shared<Pattern>, s: &str, new: &str| {
                re.0.replace_in(s, new)
            })
        },
        "strings.capture_groups" => |a| two(a, |s, re: Shared<Pattern>| re.0.capture_groups(s)),
        "strings.capture_groups_all" => {
            |a| two(a, |s, re: Shared<Pattern>| re.0.capture_groups_all(s))
        }
        "strings.capture_shape" => |a| three(a, regex::shaped),

        "json.Json.to_dynamic" => |a| one(a, dynamic::of),
        "dynamic.Dynamic.field" => |a| two(a, |d: Shared<Dynamic>, name: &str| d.field(name)),
        "dynamic.Dynamic.index" => |a| two(a, |d: Shared<Dynamic>, at: &Int| d.index(at)),
        "dynamic.Dynamic.path" => |a| two(a, |d: Shared<Dynamic>, dotted: &str| d.path(dotted)),
        "dynamic.Dynamic.as_string" => |a| one(a, |d: Shared<Dynamic>| d.as_string()),
        "dynamic.Dynamic.as_int" => |a| one(a, |d: Shared<Dynamic>| d.as_int()),
        "dynamic.Dynamic.as_float" => |a| one(a, |d: Shared<Dynamic>| d.as_float()),
        "dynamic.Dynamic.as_bool" => |a| one(a, |d: Shared<Dynamic>| d.as_bool()),
        "dynamic.Dynamic.as_list" => |a| one(a, |d: Shared<Dynamic>| d.as_list()),
        "dynamic.Dynamic.as_dict" => |a| one(a, |d: Shared<Dynamic>| d.as_dict()),
        "dynamic.Dynamic.null?" => |a| one(a, |d: Shared<Dynamic>| d.is_null()),
        "dynamic.Dynamic.has?" => |a| two(a, |d: Shared<Dynamic>, name: &str| d.has(name)),
        "dynamic.Dynamic.hash" => |a| one(a, dynamic::hash),
        "dynamic.Dynamic.inspect" => |a| one(a, |d: Shared<Dynamic>| d.text().to_owned()),
        _ => return None,
    };
    Some(host)
}

fn none<R: Outcome>(args: &[Value], answer: R) -> Result<Value, Halt> {
    match args {
        [] => answer.outcome(),
        _ => Err(refused(args)),
    }
}

/// Calls a function of so many arguments, each read as its parameter's type.
macro_rules! call {
    ($($name:ident($($arg:ident: $type:ident),+);)*) => {
        $(fn $name<'a, $($type,)+ R>(
            args: &'a [Value],
            f: impl FnOnce($($type),+) -> R,
        ) -> Result<Value, Halt>
        where
            $($type: Arg<'a>,)+
            R: Outcome,
        {
            let read = || match args {
                [$($arg),+] => Some(($($type::read($arg)?,)+)),
                _ => None,
            };
            let ($($arg,)+) = read().ok_or_else(|| refused(args))?;
            f($($arg),+).outcome()
        })*
    };
}

call! {
    one(a: A);
    two(a: A, b: B);
    three(a: A, b: B, c: C);
    four(a: A, b: B, c: C, d: D);
    five(a: A, b: B, c: C, d: D, e: E);
    six(a: A, b: B, c: C, d: D, e: E, f_: F);
    seven(a: A, b: B, c: C, d: D, e: E, f_: F, g: G);
}

/// A function of `N` arguments of one type.
fn all<'a, A, R, const N: usize>(
    args: &'a [Value],
    f: impl FnOnce([A; N]) -> R,
) -> Result<Value, Halt>
where
    A: Arg<'a>,
    R: Outcome,
{
    let read: Option<Vec<A>> = args.iter().map(A::read).collect();
    let read = read.and_then(|args| args.try_into().ok());
    f(read.ok_or_else(|| refused(args))?).outcome()
}

/// The argument at `at`, for a function whose arguments are not all one
/// closure's.
fn argument<'a, A: Arg<'a>>(args: &'a [Value], at: usize) -> Result<A, Halt> {
    let read = args.get(at).and_then(A::read);
    read.ok_or_else(|| refused(args))
}

/// The checker lets no program call a host function with other arguments.
fn refused(args: &[Value]) -> Halt {
    Halt::malformed(format!("a host function called with {args:?}"))
}

/// A fault of the program's with this text.
fn fault(text: impl Into<String>) -> Halt {
    Halt::Fault(nomi_rt::Fault::new(text))
}

fn int_from_digits(digits: Vec<&Int>, base: &Int) -> Result<Option<Int>, Fault> {
    let digits: Vec<Int> = digits.into_iter().cloned().collect();
    Int::from_digits(&digits, base)
}

/// `testing.last_or`: the last item, or `fallback` when there is none.
fn last_or(items: Vec<&Value>, fallback: &Value) -> Value {
    items.last().map_or(fallback, |last| last).clone()
}
