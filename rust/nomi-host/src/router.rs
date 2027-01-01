//! std's `http/host.Mux`: which patterns it takes, which of them a request
//! matches, and what it answers for one that none does.

use std::collections::{BTreeMap, BTreeSet};

use nomi_rt::{Bytes, Halt, Opaque, Shared};
use nomi_text::{codepoint, quote};

use crate::http::{answer_redirect, is_token, split_address, status_text};
use crate::text::utf8;
use crate::url::{unescaped_segment, Url};
use crate::value::Tried;
use crate::{class, path, text_tables};

/// What the router answers itself.
pub(crate) struct Answered {
    pub(crate) status: i64,
    /// By their canonical names.
    pub(crate) headers: BTreeMap<String, Vec<String>>,
    pub(crate) body: Bytes,
}

impl Answered {
    pub(crate) fn new(status: i64) -> Answered {
        Answered {
            status,
            headers: BTreeMap::new(),
            body: Bytes::from(&[][..]),
        }
    }

    pub(crate) fn set(&mut self, name: &str, value: impl Into<String>) {
        self.headers.insert(name.into(), vec![value.into()]);
    }

    /// The first value a header has, or "".
    pub(crate) fn get(&self, name: &str) -> &str {
        let values = self.headers.get(name).and_then(|values| values.first());
        values.map_or("", String::as_str)
    }

    /// Answers an error instead (`http.Error`).
    pub(crate) fn error(mut self, status: i64, why: &str) -> Answered {
        self.status = status;
        self.headers.remove("Content-Length");
        self.set("Content-Type", "text/plain; charset=utf-8");
        self.set("X-Content-Type-Options", "nosniff");
        self.body = Bytes::from(format!("{why}\n").as_bytes());
        self
    }

    /// `answer`, the status, and its headers' names and values, beside the
    /// body.
    pub(crate) fn flat(self) -> Flat {
        let mut out = vec!["answer".into(), self.status.to_string()];
        for (name, values) in self.headers {
            for value in values {
                out.extend([name.clone(), value]);
            }
        }
        (out, self.body)
    }
}

/// An answer as it crosses to a program.
pub(crate) type Flat = (Vec<String>, Bytes);

/// What is answered for a request whose URL does not read.
pub(crate) fn bad_target() -> Flat {
    let mut answer = Answered::new(400);
    answer.body = Bytes::from(&b"invalid request URL\n"[..]);
    answer.flat()
}

/// A part of a pattern's path.
#[derive(Clone, PartialEq)]
enum Segment {
    /// This, or the end of a path with a slash: `{$}` is the literal `/`,
    /// which no part of a path is but one that is escaped.
    Literal(Vec<u8>),
    Wild(String),
    /// What is left of the path. A pattern that ends with a slash has one
    /// without a name.
    Multi(String),
}

#[derive(Clone)]
struct Pattern {
    text: String,
    /// Or "" for every one.
    method: String,
    /// Or "" for every one.
    host: String,
    segments: Vec<Segment>,
}

/// How the requests one pattern matches stand to those another does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Relation {
    Same,
    /// It matches those and more.
    More,
    /// The other does.
    Fewer,
    Disjoint,
    /// Some match both, and each has more.
    Overlap,
}

use Relation::{Disjoint, Fewer, More, Overlap, Same};

impl Relation {
    /// How they stand in two respects.
    fn and(self, other: Relation) -> Relation {
        match (self, other) {
            (Same, other) => other,
            (Disjoint, _) | (_, Disjoint) => Disjoint,
            (Overlap, _) | (More, Fewer) | (Fewer, More) => Overlap,
            (one, Same) => one,
            (_, other) => other,
        }
    }
}

impl Segment {
    fn relation(&self, other: &Segment) -> Relation {
        use Segment::{Literal, Multi, Wild};
        match (self, other) {
            (Multi(_), Multi(_)) | (Wild(_), Wild(_)) => Same,
            (Multi(_), _) => More,
            (_, Multi(_)) => Fewer,
            (Wild(_), Literal(end)) | (Literal(end), Wild(_)) if end == b"/" => Disjoint,
            (Wild(_), _) => More,
            (_, Wild(_)) => Fewer,
            (Literal(one), Literal(other)) if one == other => Same,
            _ => Disjoint,
        }
    }

    /// What is kept of it: a literal, or a wildcard's name.
    fn word(&self) -> &[u8] {
        match self {
            Segment::Literal(literal) => literal,
            Segment::Wild(name) | Segment::Multi(name) => name.as_bytes(),
        }
    }

    /// Writes a part of a path that it matches.
    fn write(&self, out: &mut Vec<u8>) {
        out.push(b'/');
        if !matches!(self, Segment::Multi(_)) && self.word() != b"/" {
            out.extend(self.word());
        }
    }
}

impl Pattern {
    /// Reads a pattern, or says at which octet it is wrong, and how.
    fn read(pattern: &str) -> Result<Pattern, (usize, String)> {
        let split = pattern.split_once([' ', '\t']);
        let (method, rest) = split.unwrap_or(("", pattern));
        let rest = rest.trim_start_matches([' ', '\t']);
        if !method.is_empty() && !is_token(method) {
            let method = quote::quote(method.as_bytes());
            return Err((0, format!("invalid method {method}")));
        }
        let start = split.map_or(0, |(method, _)| method.len() + 1);
        let Some(slash) = rest.find('/') else {
            return Err((start, "host/path missing /".into()));
        };
        let (host, target) = rest.split_at(slash);
        if let Some(at) = host.find('{') {
            let why = "host contains '{' (missing initial '/'?)";
            return Err((start + at, why.into()));
        }
        if !matches!(method, "" | "CONNECT") && target != clean_path(target) {
            let why = "non-CONNECT pattern with unclean path can never match";
            return Err((start + slash, why.into()));
        }
        let mut names = BTreeSet::new();
        let mut parts = target[1..].split('/').peekable();
        let mut segments = Vec::new();
        let mut at = pattern.len() - target.len() + 1;
        while let Some(part) = parts.next() {
            let last = parts.peek().is_none();
            segments.push(read_segment(part, last, &mut names).map_err(|why| (at, why))?);
            at += part.len() + 1;
        }
        Ok(Pattern {
            text: pattern.into(),
            method: method.into(),
            host: host.into(),
            segments,
        })
    }

    fn ends_with_multi(&self) -> bool {
        matches!(self.segments.last(), Some(Segment::Multi(_)))
    }

    fn methods(&self, other: &Pattern) -> Relation {
        match (&self.method[..], &other.method[..]) {
            (one, other) if one == other => Same,
            ("", _) | ("GET", "HEAD") => More,
            (_, "") | ("HEAD", "GET") => Fewer,
            _ => Disjoint,
        }
    }

    fn paths(&self, other: &Pattern) -> Relation {
        let (one, two) = (&self.segments, &other.segments);
        let both = one.iter().zip(two).map(|(one, two)| one.relation(two));
        let common = both.fold(Same, Relation::and);
        match one.len().cmp(&two.len()) {
            std::cmp::Ordering::Equal => common,
            std::cmp::Ordering::Less if self.ends_with_multi() => common.and(More),
            std::cmp::Ordering::Greater if other.ends_with_multi() => common.and(Fewer),
            _ => Disjoint,
        }
    }

    /// Why this pattern may not stand beside `other`, when it may not.
    fn conflict(&self, other: &Pattern) -> Option<String> {
        let (methods, paths) = (self.methods(other), self.paths(other));
        let relation = methods.and(paths);
        if self.host != other.host || !matches!(relation, Same | Overlap) {
            return None;
        }
        let (one, two) = (&self.text, &other.text);
        Some(match (methods, paths) {
            _ if relation == Same => format!("{one} matches the same requests as {two}"),
            (_, Overlap) => {
                let both = quote::quote(&self.path(other, false));
                let ones = quote::quote(&self.path(other, true));
                let twos = quote::quote(&other.path(self, true));
                format!(
                    "{one} and {two} both match some paths, like {both}.\n\
                     But neither is more specific than the other.\n\
                     {one} matches {ones}, but {two} doesn't.\n\
                     {two} matches {twos}, but {one} doesn't."
                )
            }
            (More, _) => format!(
                "{one} matches more methods than {two}, but has a more specific path pattern"
            ),
            _ => format!(
                "{one} matches fewer methods than {two}, but has a more general path pattern"
            ),
        })
    }

    /// A path that this pattern matches: one that `other` does too, or one
    /// that it does not when it is to be `only` this one's.
    fn path(&self, other: &Pattern, only: bool) -> Vec<u8> {
        use Segment::{Literal, Multi, Wild};
        let mut out = Vec::new();
        for (one, two) in self.segments.iter().zip(&other.segments) {
            match (one, two) {
                (Multi(_) | Wild(_), _) if !only => two.write(&mut out),
                (Multi(_), Multi(_)) => {
                    out.push(b'/');
                    return out;
                }
                (Multi(name), _) => {
                    out.push(b'/');
                    if two.word() == b"/" {
                        out.extend(if name.is_empty() { "x" } else { name }.bytes());
                    }
                    return out;
                }
                (Wild(name), Literal(literal)) if name.as_bytes() == literal => {
                    out.push(b'/');
                    out.extend(literal);
                    out.push(b'x');
                }
                _ => one.write(&mut out),
            }
        }
        let shorter = self.segments.len().min(other.segments.len());
        let longer = [self, other].map(|pattern| &pattern.segments[shorter..]);
        longer.into_iter().flatten().for_each(|s| s.write(&mut out));
        out
    }
}

fn read_segment<'a>(
    segment: &'a str,
    last: bool,
    names: &mut BTreeSet<&'a str>,
) -> Result<Segment, String> {
    if segment.is_empty() && last {
        return Ok(Segment::Multi(String::new()));
    }
    let Some(at) = segment.find('{') else {
        return Ok(Segment::Literal(unescaped_segment(segment.as_bytes())));
    };
    if at != 0 {
        return Err("bad wildcard segment (must start with '{')".into());
    }
    let name = segment[1..]
        .strip_suffix('}')
        .ok_or("bad wildcard segment (must end with '}')")?;
    if name == "$" {
        return if last {
            Ok(Segment::Literal(b"/".into()))
        } else {
            Err("{$} not at end".into())
        };
    }
    let multi = name.strip_suffix("...");
    if multi.is_some() && !last {
        return Err("{...} wildcard not at end".into());
    }
    let name = multi.unwrap_or(name);
    if name.is_empty() {
        return Err("empty wildcard".into());
    }
    let is_letter = |c| c == '_' || codepoint::is_letter(c);
    let is_digit = |c| class(text_tables::DIGITS, c).is_some();
    let mut chars = name.chars();
    let named = chars.next().is_some_and(is_letter) && chars.all(|c| is_letter(c) || is_digit(c));
    let quoted = || quote::quote(name.as_bytes());
    if !named {
        return Err(format!("bad wildcard name {}", quoted()));
    }
    if !names.insert(name) {
        return Err(format!("duplicate wildcard name {}", quoted()));
    }
    Ok(match multi {
        Some(name) => Segment::Multi(name.into()),
        None => Segment::Wild(name.into()),
    })
}

/// A path as the router wants it.
fn clean_path(path: &str) -> String {
    let rooted = if path.starts_with('/') { "" } else { "/" };
    let clean = path::clean(&format!("{rooted}{path}"));
    if path.ends_with('/') && clean != "/" {
        clean + "/"
    } else {
        clean
    }
}

/// Why `pattern` is refused, or nothing.
pub(crate) fn check_pattern(pattern: &str) -> String {
    read(pattern).err().unwrap_or_default()
}

fn read(pattern: &str) -> Result<Pattern, String> {
    if pattern.is_empty() {
        return Err("invalid pattern".into());
    }
    Pattern::read(pattern).map_err(|(at, why)| format!("at offset {at}: {why}"))
}

/// A router's patterns, as the parts of a path lead to them.
#[derive(Default)]
struct Node {
    /// The pattern that ends here, by its place in the router.
    pattern: Option<usize>,
    children: BTreeMap<Vec<u8>, Node>,
    /// What a wildcard leads to, or no method, or no host.
    any: Option<Box<Node>>,
    /// The pattern whose last wildcard takes what is left here.
    multi: Option<usize>,
}

/// A pattern a path matches, and what its wildcards stand for.
type Match = (usize, Vec<Vec<u8>>);

impl Node {
    fn child(&mut self, key: &[u8]) -> &mut Node {
        match key {
            b"" => self.any.get_or_insert_default(),
            key => self.children.entry(key.into()).or_default(),
        }
    }

    fn add(&mut self, index: usize, pattern: &Pattern) {
        let hosted = self.child(pattern.host.as_bytes());
        let mut node = hosted.child(pattern.method.as_bytes());
        for segment in &pattern.segments {
            node = match segment {
                Segment::Literal(literal) => node.child(literal),
                Segment::Wild(_) => node.child(b""),
                Segment::Multi(_) => {
                    node.multi = Some(index);
                    return;
                }
            };
        }
        node.pattern = Some(index);
    }

    fn find(&self, key: &[u8]) -> Option<&Node> {
        match key {
            b"" => self.any.as_deref(),
            key => self.children.get(key),
        }
    }

    /// The most specific pattern that a path matches from here on.
    fn path(&self, path: &[u8], values: &mut Vec<Vec<u8>>, of: &[Pattern]) -> Option<usize> {
        if path.is_empty() {
            return self.pattern;
        }
        let (first, rest) = first_segment(path);
        let literal = self.find(&first);
        if let Some(found) = literal.and_then(|n| n.path(rest, values, of)) {
            return Some(found);
        }
        if first != b"/" {
            values.push(first);
            let found = self.any.as_ref().and_then(|n| n.path(rest, values, of));
            if found.is_some() {
                return found;
            }
            values.pop();
        }
        let multi = self.multi?;
        if let Some(Segment::Multi(name)) = of[multi].segments.last() {
            if !name.is_empty() {
                values.push(unescaped_segment(&path[1..]));
            }
        }
        Some(multi)
    }

    /// Those of its methods that have a pattern a path matches.
    fn methods(&self, path: &[u8], of: &[Pattern], found: &mut BTreeSet<String>) {
        for (method, node) in &self.children {
            if node.path(path, &mut Vec::new(), of).is_some() {
                found.insert(String::from_utf8_lossy(method).into_owned());
            }
        }
    }
}

/// The first part of a path that is not empty, unescaped, and what follows
/// it.
fn first_segment(path: &[u8]) -> (Vec<u8>, &[u8]) {
    if path == b"/" {
        return (b"/".into(), b"");
    }
    let path = &path[1..];
    let end = path.iter().position(|&b| b == b'/').unwrap_or(path.len());
    (unescaped_segment(&path[..end]), &path[end..])
}

/// std's `Mux`.
#[derive(Default)]
pub(crate) struct Mux {
    patterns: Vec<Pattern>,
    tree: Node,
}

impl Opaque for Mux {
    fn type_name(&self) -> &str {
        "http/host.Mux"
    }
}

/// A router of these patterns, or the first that it cannot take: `Pattern`,
/// the pattern and why.
pub(crate) fn new(patterns: Vec<&str>) -> Tried<Shared<Mux>, Vec<String>> {
    let mut mux = Mux::default();
    for text in patterns {
        let added = read(text).and_then(|pattern| mux.add(pattern));
        if let Err(why) = added {
            return Tried(Err(vec!["Pattern".into(), text.into(), why]));
        }
    }
    Tried(Ok(Shared::new(mux)))
}

impl Mux {
    fn add(&mut self, pattern: Pattern) -> Result<(), String> {
        for other in self.beside(&pattern) {
            if let Some(why) = pattern.conflict(other) {
                let [one, two] =
                    [&pattern, other].map(|pattern| quote::quote(pattern.text.as_bytes()));
                return Err(format!(
                    "pattern {one} conflicts with pattern {two}:\n{why}"
                ));
            }
        }
        self.tree.add(self.patterns.len(), &pattern);
        self.patterns.push(pattern);
        Ok(())
    }

    /// The patterns that may conflict with one, in the order they are looked at,
    /// since the first that does is named: those that end in a wildcard for
    /// the rest, and then those that agree with it, or have a wildcard, at the
    /// literal part where the fewest do.
    fn beside(&self, pattern: &Pattern) -> Vec<&Pattern> {
        let (mut found, others): (Vec<&Pattern>, Vec<&Pattern>) =
            self.patterns.iter().partition(|p| p.ends_with_multi());
        let at = |at: usize, matching: &dyn Fn(&Segment) -> bool| -> Vec<&Pattern> {
            let there = |p: &&&Pattern| p.segments.get(at).is_some_and(matching);
            others.iter().filter(there).copied().collect()
        };
        let last = pattern.segments.last();
        let ends = |segment: &Segment| segment == &Segment::Literal(b"/".into());
        if last.is_some_and(ends) {
            found.extend(at(pattern.segments.len() - 1, &ends));
            return found;
        }
        let mut fewest: Option<Vec<&Pattern>> = None;
        for (n, segment) in pattern.segments.iter().enumerate() {
            if matches!(segment, Segment::Literal(_)) {
                let mut there = at(n, &|other| other == segment);
                there.extend(at(n, &|other| matches!(other, Segment::Wild(_))));
                if fewest.as_ref().is_none_or(|few| there.len() < few.len()) {
                    fewest = Some(there);
                }
            }
        }
        found.extend(fewest.unwrap_or(others));
        found
    }

    /// Where the patterns of a host begin, and then those of every host.
    fn hosts(&self, host: &str) -> impl Iterator<Item = &Node> {
        let hosted = Some(host).filter(|host| !host.is_empty());
        let hosted = hosted.and_then(|host| self.tree.find(host.as_bytes()));
        [hosted, self.tree.any.as_deref()].into_iter().flatten()
    }

    fn find(&self, host: &str, method: &str, path: &str) -> Option<Match> {
        let methods = [method, if method == "HEAD" { "GET" } else { method }, ""];
        for host in self.hosts(host) {
            for method in methods {
                let mut values = Vec::new();
                let node = host.find(method.as_bytes());
                let found = node.and_then(|n| n.path(path.as_bytes(), &mut values, &self.patterns));
                if let Some(found) = found {
                    return Some((found, values));
                }
            }
        }
        None
    }

    /// Whether a pattern is of just this path, and does not take what is
    /// under it.
    fn is_exact(&self, found: Option<&Match>, path: &str) -> bool {
        found.is_some_and(|&(index, _)| {
            let pattern = &self.patterns[index];
            let slashes = path.matches('/').count();
            let whole = path.is_empty() || path.ends_with('/');
            !pattern.ends_with_multi() || whole && pattern.segments.len() == slashes
        })
    }

    /// Whether a path with a slash after it is one a pattern is of, where the
    /// path without it is not.
    fn wants_slash(&self, host: &str, method: &str, path: &str) -> bool {
        if path.is_empty() || path.ends_with('/') {
            return false;
        }
        let slashed = format!("{path}/");
        !self.is_exact(self.find(host, method, path).as_ref(), path)
            && self.is_exact(self.find(host, method, &slashed).as_ref(), &slashed)
    }

    /// What there is for a request: `match`, the pattern's place, the pattern
    /// and what its wildcards stand for, with no body, or what the router
    /// answers itself.
    pub(crate) fn route(&self, method: &str, host: &str, target: &str) -> Result<Flat, Halt> {
        let Ok(url) = Url::parse(target.as_bytes(), false) else {
            return Ok(bad_target());
        };
        let connects = method == "CONNECT";
        // No pattern has a host that is not UTF-8, so one is as good as none.
        let placed = String::from_utf8(url.host.clone()).unwrap_or_default();
        let host = if host.is_empty() { &placed } else { host };
        if url.request_uri() == b"*" {
            let mut answer = Answered::new(400);
            answer.set("Connection", "close");
            return Ok(answer.flat());
        }
        let escaped = utf8(url.escaped_path())?;
        let path = if connects {
            escaped.clone()
        } else {
            clean_path(&escaped)
        };
        let named = match split_address(host) {
            Ok((name, _)) if !connects && host.contains(':') => name,
            _ => host,
        };
        // All but the match of a CONNECT is by the URL's host.
        let asked = if connects { &placed } else { named };
        let slashed = self.wants_slash(asked, method, &path);
        if slashed || path != escaped {
            let to = path + if slashed { "/" } else { "" };
            let to = utf8(Url::of_path(&to, &url.raw_query).format())?;
            let status = 307i64.into();
            return Ok(answer_redirect(method, target, Vec::new(), &to, &status));
        }
        if let Some((index, values)) = self.find(named, method, &path) {
            let pattern = &self.patterns[index];
            let mut out = vec!["match".into(), index.to_string(), pattern.text.clone()];
            let names = pattern.segments.iter().filter_map(|segment| match segment {
                Segment::Wild(name) | Segment::Multi(name) => Some(name),
                Segment::Literal(_) => None,
            });
            // An empty part of a CONNECT's path matches and has no value, so there
            // can be fewer values than names.
            for (name, value) in names.filter(|name| !name.is_empty()).zip(values) {
                out.extend([name.clone(), utf8(value)?]);
            }
            return Ok((out, Bytes::from(&[][..])));
        }
        let mut allowed = BTreeSet::new();
        for host in self.hosts(asked) {
            for end in ["", "/"] {
                if end.is_empty() || !path.ends_with('/') {
                    let path = format!("{path}{end}");
                    host.methods(path.as_bytes(), &self.patterns, &mut allowed);
                }
            }
        }
        if allowed.contains("GET") {
            allowed.insert("HEAD".into());
        }
        if allowed.is_empty() {
            return Ok(Answered::new(404).error(404, "404 page not found").flat());
        }
        let mut answer = Answered::new(405);
        let allowed: Vec<String> = allowed.into_iter().collect();
        answer.set("Allow", allowed.join(", "));
        Ok(answer.error(405, status_text(405)).flat())
    }
}
