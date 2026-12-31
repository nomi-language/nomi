//! `nomi run --web`: serves a program to a browser on this machine, and builds
//! it again on every change (cmd/nomi/run_web.go).
//!
//! The page is the one that `nomi build --web` writes, held in memory, with a
//! script added that listens to `/__nomi/events`. That is a stream of the
//! server's [`State`]. The script loads the page again when the state is
//! another than the page's own, and shows a build's error over it.
//!
//! The server answers one request on each connection, on a thread for each. It
//! listens on the loopback addresses alone.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nomi_host::{content_type, is_colored, words};
use nomi_text::quote::quote;

use super::super::files::{self, shown};
use super::super::run::{USAGE, WATCH, WATCH_WITH_WEB};
use super::super::watch::{listed, Next, Watcher};
use super::super::{is_flag, say, takes_all_calls, unknown_flag, Ended, Standard, Words};
use super::{escaped, files_of, title, Statics};

/// Where a free port is looked for.
const PORTS: std::ops::RangeInclusive<u16> = 8000..=8099;

/// Names the command that opens a page, or `none` for no command.
const BROWSER: &str = "NOMI_BROWSER";

/// The script that is added to each page.
const SCRIPT: &str = include_str!("../../../assets/nomi-dev.js");

/// The page before a build has gone well: the script alone.
const PLACEHOLDER: &str = r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta name="color-scheme" content="light dark">
    <title>{title}</title>
  </head>
  <body></body>
</html>
"#;

/// How a program is served.
#[derive(Default)]
pub(in super::super) struct Serving {
    /// The port, 0 for any, or the first free one of [`PORTS`].
    port: Option<u16>,
    opens: bool,
    folder: Option<String>,
    /// Whether it is served since it draws, and not since it was asked for.
    draws: bool,
}

/// Does a `nomi run` whose words begin with one of the web's flags.
pub(in super::super) fn command(args: &[String]) -> Ended {
    let mut how = Serving::default();
    let (mut web, mut path) = (false, None);
    let mut words = Words::of(args);
    while let Some(word) = words.next() {
        let needs = |flag| format!("nomi run: {flag} needs a value\n{USAGE}");
        match word {
            _ if takes_all_calls(word) => {}
            "--web" => web = true,
            "--open" => how.opens = true,
            WATCH => return Err(WATCH_WITH_WEB.into()),
            _ => {
                if let Some(port) = words.value(word, "--port") {
                    let port = port.ok_or_else(|| needs("--port"))?;
                    how.port = Some(port.parse().map_err(|_| {
                        let port = quote(port.as_bytes());
                        format!("nomi run: --port takes a port number; got {port}")
                    })?);
                } else if let Some(dir) = words.value(word, "--static") {
                    let dir = dir.ok_or_else(|| needs("--static"))?;
                    if dir.is_empty() {
                        return Err(format!("nomi run: --static takes a folder\n{USAGE}"));
                    }
                    how.folder = Some(dir.to_string());
                } else if is_flag(word) {
                    return Err(unknown_flag("nomi run", word, USAGE));
                } else if path.is_some() {
                    let word = quote(word.as_bytes());
                    return Err(format!("nomi run --web: unexpected argument {word}; a program in the browser takes no arguments\n{USAGE}"));
                } else {
                    path = Some(word.to_string());
                }
            }
        }
    }
    if !web {
        return Err(format!(
            "nomi run: --port, --open and --static need --web\n{USAGE}"
        ));
    }
    let entry = files::program("run", USAGE, &path.unwrap_or_else(files::here))?;
    serve(&entry, how)
}

/// Serves a program that draws, in the browser that this opens.
pub(in super::super) fn drawing(entry: &Path) -> Ended {
    let how = Serving {
        opens: true,
        draws: true,
        ..Serving::default()
    };
    serve(entry, how)
}

fn serve(entry: &Path, how: Serving) -> Ended {
    let own = |why: String| format!("nomi run --web: {why}");
    let statics = Statics::of("run", entry, how.folder.as_deref())?;
    statics.refuse(&statics.names()).map_err(own)?;
    let (listeners, port) = listen(how.port).map_err(own)?;
    let dev = Arc::new(Dev {
        title: title(entry),
        statics,
        state: Mutex::default(),
        announced: Condvar::new(),
    });
    let (name, url) = (shown(entry), format!("http://localhost:{port}/"));
    let print = |text: &str| say(Standard::Output, text);
    if how.draws {
        print(&format!(
            "this program draws, so it runs in your browser at {url}"
        ));
    }
    // They are looked at before the first build, so that an edit made while it
    // goes on is seen.
    let mut sources = files::of_a_program(entry);
    let watched = |sources: &[PathBuf]| [dev.statics.paths(), sources.to_vec()].concat();
    let mut watcher = Watcher::over(watched(&sources))?;
    print(&format!("building {name}"));
    dev.build(entry);
    dev.announce();
    for listener in listeners {
        let dev = dev.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let dev = dev.clone();
                std::thread::spawn(move || dev.answer(stream));
            }
        });
    }
    print(&format!("serving {name} at {url} (Ctrl-C stops)"));
    if how.opens {
        if let Err(why) = open(&url) {
            let why = own(format!("opening a browser: {why}"));
            say(Standard::Error, &why);
        }
    }
    loop {
        let changed = match watcher.next(|| watched(&sources)) {
            Next::Changed(changed) => changed,
            Next::Signal(_) => return Ok(0),
        };
        let is_static = |x: &PathBuf| x.starts_with(&dev.statics.dir) && !sources.contains(x);
        let (statics, own): (Vec<_>, Vec<_>) = changed.into_iter().partition(is_static);
        if !statics.is_empty() {
            print(&format!("{} changed; reloading", listed(&statics)));
            dev.statics_changed();
        }
        if !own.is_empty() {
            print(&format!("{} changed; rebuilding", listed(&own)));
            dev.build(entry);
            // The program may load other files now.
            sources = files::of_a_program(entry);
        }
        watcher.look_at(watched(&sources));
        // An edit that a page's script makes once it hears of this is seen.
        dev.announce();
    }
}

impl Statics {
    fn paths(&self) -> Vec<PathBuf> {
        let names = self.names().into_iter();
        names.map(|x| self.dir.join(x)).collect()
    }
}

#[derive(Default)]
struct State {
    /// The files of the last build that went well.
    files: Arc<HashMap<String, Vec<u8>>>,
    /// How many have. The page says this as `build`.
    builds: u32,
    /// How many times the static files have changed.
    statics: u32,
    build_error: String,
    static_error: String,
    /// What the pages that listen are told, and how many times they have been.
    said: String,
    times: u64,
}

struct Dev {
    title: String,
    statics: Statics,
    state: Mutex<State>,
    announced: Condvar,
}

/// What is answered: a status, the type of what follows, and that.
type Answer = (u16, &'static str, Vec<u8>);

const TEXT: &str = "text/plain; charset=utf-8";
const HTML: &str = "text/html; charset=utf-8";

fn not_found() -> Answer {
    (404, TEXT, b"404 page not found\n".to_vec())
}

impl Dev {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Builds the program, or goes on with the last build that went well and
    /// says why this one did not.
    fn build(&self, entry: &Path) {
        let began = Instant::now();
        let built = files_of(entry, &[]);
        let mut state = self.state();
        match built {
            Ok(files) => {
                state.files = Arc::new(files.into_iter().collect());
                state.builds += 1;
                state.build_error.clear();
                let time = began.elapsed().as_secs_f64();
                say(Standard::Output, &format!("built in {time:.1}s"));
            }
            Err(why) => {
                let text = why.text(is_colored(Standard::Error));
                say(Standard::Error, &text);
                if state.builds > 0 {
                    let text = "the build failed; serving the last good build";
                    say(Standard::Output, text);
                }
                state.build_error = plain(&text).trim_end_matches('\n').to_string();
            }
        }
    }

    fn statics_changed(&self) {
        let refused = self.statics.refuse(&self.statics.names());
        let mut state = self.state();
        state.statics += 1;
        state.static_error.clear();
        if let Err(why) = refused {
            state.static_error = format!("nomi run --web: {why}");
            say(Standard::Error, &state.static_error);
        }
    }

    /// Tells every page that listens how things are.
    fn announce(&self) {
        let mut state = self.state();
        let errors = [&state.build_error, &state.static_error];
        let errors: Vec<&str> = errors.map(|x| &**x).into_iter().collect();
        let errors: Vec<&str> = errors.into_iter().filter(|x| !x.is_empty()).collect();
        let (builds, statics) = (state.builds, state.statics);
        let error = json_string(&errors.join("\n\n"));
        state.said = format!(r#"{{"build":{builds},"static":{statics},"error":{error}}}"#);
        state.times += 1;
        drop(state);
        self.announced.notify_all();
    }

    fn answer(&self, mut stream: TcpStream) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let Some((method, target)) = asked(&mut stream) else {
            let _ = respond(&mut stream, false, &(400, TEXT, b"bad request\n".to_vec()));
            return;
        };
        let is_head = method == "HEAD";
        if !is_head && method != "GET" {
            let refused = (405, TEXT, b"method not allowed\n".to_vec());
            let _ = respond(&mut stream, false, &refused);
            return;
        }
        let name = name_of(&target);
        // A page that is gone ends either.
        let _ = match name == "__nomi/events" && !is_head {
            true => self.tell(&mut stream),
            false => respond(&mut stream, is_head, &self.file(name)),
        };
    }

    /// What there is at `name`, the path from the root.
    fn file(&self, mut name: String) -> Answer {
        if name.is_empty() {
            name = "index.html".into();
        }
        if name == "__nomi/dev.js" {
            return (200, "text/javascript; charset=utf-8", SCRIPT.into());
        }
        if name.split('/').any(|x| x.starts_with('.')) || name.starts_with("__nomi/") {
            return not_found();
        }
        let files = self.state().files.clone();
        let is_page = name == "index.html";
        // A static file, or the page of a static folder, comes before the page
        // that is written.
        if super::is_written(&name) {
            return match files.get(&name) {
                Some(data) => (200, type_of(&name), data.clone()),
                None => not_found(),
            };
        }
        let mut path = self.statics.dir.join(&name);
        if path.is_dir() {
            path.push("index.html");
            name.push_str("/index.html");
        }
        if path.is_file() {
            return match std::fs::read(&path) {
                Ok(page) if name.ends_with(".html") => (200, HTML, self.with_script(page)),
                Ok(data) => (200, content_type(&name, &data), data),
                Err(why) => (500, TEXT, format!("{}\n", words(&why)).into()),
            };
        }
        if !is_page {
            return not_found();
        }
        let page = match files.get("index.html") {
            Some(page) => page.clone(),
            None => PLACEHOLDER
                .replace("{title}", &escaped(&self.title))
                .into_bytes(),
        };
        (200, HTML, self.with_script(page))
    }

    /// `page` with the script before the end of its head, or at its own end.
    fn with_script(&self, mut page: Vec<u8>) -> Vec<u8> {
        let state = self.state();
        let (builds, statics) = (state.builds, state.statics);
        drop(state);
        let script = format!("<script type=\"module\" src=\"/__nomi/dev.js?build={builds}&amp;static={statics}\"></script>");
        let end = b"</head>";
        let at = page
            .windows(end.len())
            .position(|x| x.eq_ignore_ascii_case(end));
        match at {
            Some(at) => drop(page.splice(at..at, format!("  {script}\n  ").into_bytes())),
            None => page.extend(format!("\n{script}\n").into_bytes()),
        }
        page
    }

    /// Tells a page how things are now, and again each time that they are
    /// announced.
    fn tell(&self, stream: &mut TcpStream) -> std::io::Result<()> {
        stream.write_all(b"HTTP/1.1 200 OK\r\nCache-Control: no-cache\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n")?;
        let mut heard = 0;
        loop {
            let state = self.state();
            let state = self.announced.wait_while(state, |x| x.times == heard);
            let state = state.unwrap_or_else(PoisonError::into_inner);
            heard = state.times;
            let said = format!("data: {}\n\n", state.said);
            drop(state);
            stream.write_all(said.as_bytes())?;
        }
    }
}

/// The method and the target of the request on `stream`.
fn asked(stream: &mut TcpStream) -> Option<(String, String)> {
    const MOST: usize = 64 << 10;
    let mut head = Vec::new();
    let mut chunk = [0; 4096];
    while !head.windows(4).any(|x| x == b"\r\n\r\n") {
        let count = stream.read(&mut chunk).ok()?;
        head.extend_from_slice(&chunk[..count]);
        if count == 0 || head.len() > MOST {
            return None;
        }
    }
    let line = head.split(|&x| x == b'\r').next()?;
    let line = str::from_utf8(line).ok()?;
    match line.split(' ').collect::<Vec<_>>()[..] {
        [method, target, version] if version.starts_with("HTTP/1.") => {
            Some((method.to_string(), target.to_string()))
        }
        _ => None,
    }
}

/// The path that a request's target names, from the root and with no step up
/// out of it.
fn name_of(target: &str) -> String {
    let path = target.split(['?', '#']).next().unwrap_or_default();
    let mut octets = Vec::new();
    let mut rest = path.as_bytes();
    while let [first, after @ ..] = rest {
        let digits = after.get(..2).and_then(|x| str::from_utf8(x).ok());
        let code = digits.and_then(|x| u8::from_str_radix(x, 16).ok());
        rest = match (first, code) {
            (b'%', Some(code)) => {
                octets.push(code);
                &after[2..]
            }
            _ => {
                octets.push(*first);
                after
            }
        };
    }
    let path = String::from_utf8_lossy(&octets).into_owned();
    let mut parts = Vec::new();
    // A name with one of these is none of a file's here, and on Windows it
    // could be a path of its own.
    for part in path.split(['/', '\\', '\0', ':']) {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    parts.join("/")
}

fn type_of(name: &str) -> &'static str {
    match name.rsplit('.').next() {
        Some("wasm") => "application/wasm",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("nomil") => "application/octet-stream",
        _ => TEXT,
    }
}

fn respond(stream: &mut TcpStream, is_head: bool, answer: &Answer) -> std::io::Result<()> {
    let (status, kind, body) = answer;
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Internal Server Error",
    };
    let head = format!("HTTP/1.1 {status} {reason}\r\nCache-Control: no-cache\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(head.as_bytes())?;
    if !is_head {
        stream.write_all(body)?;
    }
    stream.flush()
}

/// Listens on `port`, on each of the addresses that `localhost` is: a browser
/// may try either, so a port that another server has on one is not free.
fn listen(port: Option<u16>) -> Result<(Vec<TcpListener>, u16), String> {
    let on = |port: u16| -> Result<_, (ErrorKind, String)> {
        let failed = |at: SocketAddr, why: std::io::Error| {
            let family = if at.is_ipv4() { "tcp4" } else { "tcp6" };
            (
                why.kind(),
                format!("listen {family} {at}: bind: {}", words(&why)),
            )
        };
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let four = TcpListener::bind(at).map_err(|why| failed(at, why))?;
        let port = four.local_addr().map_or(port, |x| x.port());
        let at = SocketAddr::from((Ipv6Addr::LOCALHOST, port));
        match TcpListener::bind(at) {
            Ok(six) => Ok((vec![four, six], port)),
            Err(why) if why.kind() == ErrorKind::AddrInUse => Err(failed(at, why)),
            // This machine has no such address.
            Err(_) => Ok((vec![four], port)),
        }
    };
    match port {
        None => PORTS.into_iter().find_map(|x| on(x).ok()).ok_or_else(|| {
            let (first, last) = PORTS.into_inner();
            format!("no free port from {first} to {last}; name one with --port")
        }),
        Some(0) => {
            // One that is free on the first address may be taken on the other.
            let mut tried = on(0);
            for _ in 0..9 {
                if tried.is_ok() {
                    break;
                }
                tried = on(0);
            }
            tried.map_err(|x| x.1)
        }
        Some(port) => on(port).map_err(|(kind, why)| match kind {
            ErrorKind::AddrInUse => format!("port {port} is in use"),
            _ => why,
        }),
    }
}

/// Opens `url` in the browser, which it does not wait for.
fn open(url: &str) -> Result<(), String> {
    let named = std::env::var(BROWSER).unwrap_or_default();
    let words: &[&str] = match &*named {
        "none" => return Ok(()),
        "" if cfg!(target_os = "macos") => &["open"],
        "" if cfg!(windows) => &["rundll32", "url.dll,FileProtocolHandler"],
        "" => &["xdg-open"],
        named => &[named],
    };
    let mut command = Command::new(words[0]);
    command.args(&words[1..]).arg(url);
    let none = (Stdio::null(), Stdio::null(), Stdio::null());
    command.stdin(none.0).stdout(none.1).stderr(none.2);
    let child = command.spawn();
    let mut child = child.map_err(|why| format!("{}: {}", words[0], nomi_host::words(&why)))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// `text` without what colors it.
fn plain(text: &str) -> String {
    let mut parts = text.split("\x1b[");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let rest = part.trim_start_matches(|x: char| x.is_ascii_digit() || x == ';');
        out += rest.strip_prefix('m').unwrap_or(part);
    }
    out
}

fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for x in text.chars() {
        match x {
            '"' | '\\' => out.extend(['\\', x]),
            x if x < ' ' => out += &format!("\\u{:04x}", x as u32),
            x => out.push(x),
        }
    }
    out + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_names_a_file_below_the_root() {
        for (target, want) in [
            ("/", ""),
            ("/a/b.css?x=/y", "a/b.css"),
            ("/a//./b/../c", "a/c"),
            ("/../../etc/passwd", "etc/passwd"),
            ("/%2e%2e/%2E%2E/x", "x"),
            ("/caf%C3%A9%20.png", "café .png"),
            ("/100%", "100%"),
        ] {
            assert_eq!(name_of(target), want, "{target}");
        }
    }

    #[test]
    fn what_a_page_is_told_is_json() {
        assert_eq!(plain("a \x1b[1;31mred\x1b[0m b"), "a red b");
        assert_eq!(json_string("a \"b\"\n\\"), r#""a \"b\"\u000a\\""#);
    }
}
