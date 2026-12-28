//! The functions of std's `http/host` that open no connection, as Go's
//! `net/http`, `net`, `crypto/tls` and `mime/multipart` answer them
//! (internal/stdhttp).

use std::collections::{BTreeMap, BTreeSet};

use nomi_num::Int;
use nomi_rt::{Bytes, Halt};
use nomi_text::{codepoint, quote};
use nomi_zones::civil::Naive;

use crate::digest::{sha1, sha256};
use crate::encoding::{base64_encode, base64_padded, hex_encode};
use crate::fault;
use crate::url::Url;
use crate::value::Tried;
use crate::{class, gotime, html, path, text, text_tables};

/// Whether `s` may name a header, a cookie or a method.
pub(crate) fn is_token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(in_token)
}

fn in_token(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

/// `s` without the space HTTP allows around a value.
pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\n', '\r'])
}

/// A header's name as Go writes it: a capital at the start and after each
/// dash. A name that is no token is as it was.
pub(crate) fn canonical_key(name: &str) -> String {
    if !is_token(name) {
        return name.into();
    }
    let mut previous = '-';
    let canonical = name.chars().map(|c| {
        let starts = previous == '-';
        previous = c;
        if starts {
            c.to_ascii_uppercase()
        } else {
            c.to_ascii_lowercase()
        }
    });
    canonical.collect()
}

/// Headers by their canonical names, from a flat list of names and values.
type Headers<'a> = BTreeMap<String, Vec<&'a str>>;

fn headers<'a>(flat: &[&'a str]) -> Headers<'a> {
    let mut headers = Headers::new();
    for pair in flat.chunks_exact(2) {
        headers
            .entry(canonical_key(pair[0]))
            .or_default()
            .push(pair[1]);
    }
    headers
}

/// The headers as a message has them, but for those `except` names.
pub(crate) fn headers_wire(flat: Vec<&str>, except: Vec<&str>) -> String {
    let except: BTreeSet<String> = except.into_iter().map(canonical_key).collect();
    let mut out = String::new();
    for (name, values) in headers(&flat) {
        if except.contains(&name) || !is_token(&name) {
            continue;
        }
        for value in values {
            let value = value.replace(['\n', '\r'], " ");
            out.push_str(&format!("{name}: {}\r\n", trim(&value)));
        }
    }
    out
}

/// The two numbers of `HTTP/1.1`, or nothing.
pub(crate) fn version(text: &str) -> Vec<i64> {
    match text.as_bytes() {
        [b'H', b'T', b'T', b'P', b'/', major, b'.', minor]
            if major.is_ascii_digit() && minor.is_ascii_digit() =>
        {
            vec![i64::from(major - b'0'), i64::from(minor - b'0')]
        }
        _ => Vec::new(),
    }
}

/// The user and the password of an `Authorization` header, or nothing.
pub(crate) fn basic_auth(header: &str) -> Vec<String> {
    let read = || {
        let (scheme, rest) = header.split_at_checked("Basic ".len())?;
        if !scheme.eq_ignore_ascii_case("Basic ") {
            return None;
        }
        let text = String::from_utf8(base64_padded(rest.as_bytes())?).ok()?;
        let (user, password) = text.split_once(':')?;
        Some(vec![user.into(), password.into()])
    };
    read().unwrap_or_default()
}

/// Why a request a browser sent from another site is refused, or nothing.
pub(crate) fn cross_origin(
    method: &str,
    host: &str,
    flat: Vec<&str>,
    trusted: Vec<&str>,
) -> String {
    let headers = headers(&flat);
    let header = |name: &str| headers.get(name).map_or("", |values| values[0]);
    let origin = header("Origin");
    let refused = match header("Sec-Fetch-Site") {
        "same-origin" | "none" => return String::new(),
        "" if origin.is_empty() => return String::new(),
        "" => {
            let from = Url::parse(origin.as_bytes(), false);
            if from.is_ok_and(|from| from.host == host.as_bytes()) {
                return String::new();
            }
            "cross-origin request detected, and/or browser is out of date: Sec-Fetch-Site is \
             missing, and Origin does not match Host"
        }
        _ => "cross-origin request detected from Sec-Fetch-Site header",
    };
    let safe = matches!(method, "GET" | "HEAD" | "OPTIONS");
    if safe || trusted.contains(&origin) && is_origin(origin) {
        return String::new();
    }
    refused.into()
}

/// Whether `text` is a scheme and a host, and no more.
fn is_origin(text: &str) -> bool {
    Url::parse(text.as_bytes(), false).is_ok_and(|url| {
        let more = [&url.path, &url.raw_query, &url.fragment];
        !url.scheme.is_empty() && !url.host.is_empty() && more.iter().all(|part| part.is_empty())
    })
}

/// Which versions of TLS take a suite, as `tls_version` counts them.
const UP_TO_12: &[i64] = &[10, 11, 12];
const ONLY_12: &[i64] = &[12];
const ONLY_13: &[i64] = &[13];

type Suite = (i64, &'static str, &'static [i64]);

const SUITES: [Suite; 13] = [
    (0x1301, "TLS_AES_128_GCM_SHA256", ONLY_13),
    (0x1302, "TLS_AES_256_GCM_SHA384", ONLY_13),
    (0x1303, "TLS_CHACHA20_POLY1305_SHA256", ONLY_13),
    (0xc009, "TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA", UP_TO_12),
    (0xc00a, "TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA", UP_TO_12),
    (0xc013, "TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA", UP_TO_12),
    (0xc014, "TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA", UP_TO_12),
    (0xc02b, "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256", ONLY_12),
    (0xc02c, "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384", ONLY_12),
    (0xc02f, "TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256", ONLY_12),
    (0xc030, "TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384", ONLY_12),
    (
        0xcca8,
        "TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256",
        ONLY_12,
    ),
    (
        0xcca9,
        "TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256",
        ONLY_12,
    ),
];

const INSECURE_SUITES: [Suite; 12] = [
    (0x0005, "TLS_RSA_WITH_RC4_128_SHA", UP_TO_12),
    (0x000a, "TLS_RSA_WITH_3DES_EDE_CBC_SHA", UP_TO_12),
    (0x002f, "TLS_RSA_WITH_AES_128_CBC_SHA", UP_TO_12),
    (0x0035, "TLS_RSA_WITH_AES_256_CBC_SHA", UP_TO_12),
    (0x003c, "TLS_RSA_WITH_AES_128_CBC_SHA256", ONLY_12),
    (0x009c, "TLS_RSA_WITH_AES_128_GCM_SHA256", ONLY_12),
    (0x009d, "TLS_RSA_WITH_AES_256_GCM_SHA384", ONLY_12),
    (0xc007, "TLS_ECDHE_ECDSA_WITH_RC4_128_SHA", UP_TO_12),
    (0xc011, "TLS_ECDHE_RSA_WITH_RC4_128_SHA", UP_TO_12),
    (0xc012, "TLS_ECDHE_RSA_WITH_3DES_EDE_CBC_SHA", UP_TO_12),
    (0xc023, "TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256", ONLY_12),
    (0xc027, "TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256", ONLY_12),
];

/// Each cipher suite's number, name, whether it is insecure and its versions.
pub(crate) fn cipher_suites(insecure: bool) -> Vec<Vec<String>> {
    let suites = if insecure {
        &INSECURE_SUITES[..]
    } else {
        &SUITES
    };
    let row = |&(id, name, versions): &Suite| {
        let mut row = vec![id.to_string(), name.into(), insecure.to_string()];
        row.extend(versions.iter().map(i64::to_string));
        row
    };
    suites.iter().map(row).collect()
}

/// A suite's name, or its number in hexadecimal.
pub(crate) fn cipher_suite_name(id: &Int) -> String {
    let mut suites = SUITES.iter().chain(&INSECURE_SUITES);
    if let Some(&(_, name, _)) = suites.find(|suite| Some(suite.0) == id.as_i64()) {
        return name.into();
    }
    let digits = match (id.as_i64(), id.abs().as_big()) {
        (Some(id @ 0..=0xffff), _) => format!("{id:04X}"),
        (_, Some(big)) => big.to_str_radix(16).to_uppercase(),
        (id, None) => format!("{:X}", id.unwrap_or_default().unsigned_abs()),
    };
    let sign = if id.is_negative() { "-" } else { "" };
    format!("{sign}0x{digits}")
}

/// The host and the port of an address, or what is wrong with it as
/// `NetError`'s parts.
pub(crate) fn split_host_port(address: &str) -> Tried<Vec<String>, Vec<String>> {
    let wrong = |why: &str| vec!["InvalidAddress".into(), address.into(), why.into()];
    Tried(match split_address(address) {
        Ok((host, port)) => Ok(vec![host.into(), port.into()]),
        Err(why) => Err(wrong(why)),
    })
}

fn split_address(address: &str) -> Result<(&str, &str), &'static str> {
    const MISSING_PORT: &str = "missing port in address";
    const TOO_MANY_COLONS: &str = "too many colons in address";
    let colon = address.rfind(':').ok_or(MISSING_PORT)?;
    let (host, beside, after) = if let Some(inner) = address.strip_prefix('[') {
        let end = address.find(']').ok_or("missing ']' in address")?;
        if end + 1 != colon {
            let colon_next = address[end + 1..].starts_with(':');
            return Err(if colon_next {
                TOO_MANY_COLONS
            } else {
                MISSING_PORT
            });
        }
        (&address[1..end], inner, &address[end + 1..])
    } else {
        let host = &address[..colon];
        if host.contains(':') {
            return Err(TOO_MANY_COLONS);
        }
        (host, address, address)
    };
    if beside.contains('[') {
        return Err("unexpected '[' in address");
    }
    if after.contains(']') {
        return Err("unexpected ']' in address");
    }
    Ok((host, &address[colon + 1..]))
}

pub(crate) fn join_host_port(host: &str, port: &str) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// What a server answers a WebSocket client's key with.
pub(crate) fn ws_accept_key(key: &str) -> String {
    let said = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64_encode(&sha1(said.as_bytes()), true)
}

pub(crate) fn ws_valid_key(key: &str) -> bool {
    base64_padded(key.as_bytes()).is_some_and(|key| key.len() == 16)
}

/// The `Sec-WebSocket-Extensions` that answers these, or nothing when none of
/// them is a compression the server does.
pub(crate) fn ws_deflate_response(offers: Vec<&str>) -> &'static str {
    let elements = offers.iter().flat_map(|offer| offer.split(','));
    let mut elements = elements
        .map(str::trim)
        .filter(|element| !element.is_empty());
    let answers = elements.try_fold(false, |found, element| {
        // One that is no extension spoils them all.
        read_extension(element).map(|does| found || does)
    });
    match answers {
        Some(true) => "permessage-deflate; server_no_context_takeover; client_no_context_takeover",
        _ => "",
    }
}

/// Whether the server does the extension one element offers, or `None` when it
/// is no extension.
fn read_extension(element: &str) -> Option<bool> {
    let lower = |s: &str| s.trim().chars().map(text::to_lower).collect::<String>();
    let mut parts = element.split(';');
    let name = lower(parts.next()?);
    if name.is_empty() {
        return None;
    }
    let mut does = name == "permessage-deflate";
    let mut seen = BTreeSet::new();
    for part in parts {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        let (name, value) = (lower(name), value.trim().trim_matches('"'));
        if name.is_empty() {
            return None;
        }
        // A name given twice is refused.
        does &= match &name[..] {
            "server_no_context_takeover" | "client_no_context_takeover" => value.is_empty(),
            "server_max_window_bits" => value == "15",
            "client_max_window_bits" => {
                matches!(
                    value,
                    "" | "8" | "9" | "10" | "11" | "12" | "13" | "14" | "15"
                )
            }
            _ => false,
        };
        does &= seen.insert(name);
    }
    Some(does)
}

/// The content type and the body of a form of these parts, which are lists
/// one after another: `v`, a name and a value; `f`, a field, a file name, a
/// type and its data; `r`, a count, so many names and values of headers, and
/// the data. The boundary is made from the parts, so the same form is the
/// same octets.
pub(crate) fn encode_multipart(items: Vec<&[u8]>) -> Result<Vec<Bytes>, Halt> {
    let mut said = Vec::new();
    for item in &items {
        said.extend(item.len().to_string().bytes());
        said.extend_from_slice(item);
    }
    let boundary = &hex_encode(&sha256(&said))[..30];
    let mut out: Vec<u8> = Vec::new();
    let mut write = |headers: &[(&[u8], &[u8])], data: &[u8]| {
        if !out.is_empty() {
            out.extend(b"\r\n");
        }
        out.extend(format!("--{boundary}\r\n").bytes());
        for (name, value) in headers {
            out.extend([name, &b": "[..], value, b"\r\n"].concat());
        }
        out.extend(b"\r\n");
        out.extend(data);
    };
    let mut rest = &items[..];
    while let [kind, after @ ..] = rest {
        rest = match (*kind, after) {
            (b"v", [name, value, rest @ ..]) => {
                let quoted = escape_quotes(name);
                let disposition = [&b"form-data; name=\""[..], &quoted, b"\""].concat();
                write(&[(b"Content-Disposition", &disposition)], value);
                rest
            }
            (b"f", [field, file, kind, data, rest @ ..]) => {
                let disposition = disposition(field, file);
                let headers = [
                    (&b"Content-Disposition"[..], &disposition[..]),
                    (b"Content-Type", kind),
                ];
                write(&headers, data);
                rest
            }
            (b"r", [count, after @ ..]) => {
                let (headers, data, rest) = raw_part(count, after)
                    .ok_or_else(|| Halt::malformed("a multipart part with too few items"))?;
                let headers = headers.iter().map(|(name, value)| (&name[..], *value));
                write(&headers.collect::<Vec<_>>(), data);
                rest
            }
            (b"v" | b"f" | b"r", _) => {
                return Err(Halt::malformed("a multipart part with too few items"));
            }
            _ => {
                let kind = String::from_utf8_lossy(kind);
                let kind = kind.trim();
                let why = format!("http: a multipart part of unknown kind {kind}");
                return Err(fault(why));
            }
        };
    }
    out.extend(format!("\r\n--{boundary}--\r\n").bytes());
    let kind = format!("multipart/form-data; boundary={boundary}");
    Ok(vec![Bytes::from(kind.as_bytes()), Bytes::from(&out[..])])
}

/// A part's headers in the order of their names, its data and the items after
/// it.
type RawPart<'a, 'b> = (Vec<(Vec<u8>, &'a [u8])>, &'a [u8], &'b [&'a [u8]]);

fn raw_part<'a, 'b>(count: &[u8], items: &'b [&'a [u8]]) -> Option<RawPart<'a, 'b>> {
    let count: usize = std::str::from_utf8(count).ok()?.parse().unwrap_or(0);
    let (flat, rest) = items.split_at_checked(count.checked_mul(2)?)?;
    let (data, rest) = rest.split_first()?;
    let name = |name: &[u8]| match std::str::from_utf8(name) {
        Ok(name) => canonical_key(name).into_bytes(),
        Err(_) => name.to_vec(),
    };
    let headers = flat.chunks_exact(2).map(|pair| (name(pair[0]), pair[1]));
    let mut headers: Vec<_> = headers.collect();
    headers.sort_by(|a, b| a.0.cmp(&b.0));
    Some((headers, data, rest))
}

fn escape_quotes(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &b in s {
        match b {
            b'\\' | b'"' => out.extend([b'\\', b]),
            b'\r' => out.extend(b"%0D"),
            b'\n' => out.extend(b"%0A"),
            _ => out.push(b),
        }
    }
    out
}

fn disposition(field: &[u8], file: &[u8]) -> Vec<u8> {
    let (field, file) = (escape_quotes(field), escape_quotes(file));
    let parts = [
        b"form-data; name=\"",
        &field[..],
        b"\"; filename=\"",
        &file,
        b"\"",
    ];
    parts.concat()
}

/// What a form's part says of a file. The octets written are those of two
/// Strings.
pub(crate) fn file_disposition(field: &str, file: &str) -> String {
    let written = disposition(field.as_bytes(), file.as_bytes());
    String::from_utf8_lossy(&written).into_owned()
}

/// Why Go's router refuses `pattern`, or nothing.
pub(crate) fn check_pattern(pattern: &str) -> String {
    if pattern.is_empty() {
        return "invalid pattern".into();
    }
    match read_pattern(pattern) {
        Ok(()) => String::new(),
        Err((at, why)) => format!("at offset {at}: {why}"),
    }
}

fn read_pattern(pattern: &str) -> Result<(), (usize, String)> {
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
    let mut segments = target[1..].split('/').peekable();
    let mut at = pattern.len() - target.len() + 1;
    while let Some(segment) = segments.next() {
        let last = segments.peek().is_none();
        read_segment(segment, last, &mut names).map_err(|why| (at, why))?;
        at += segment.len() + 1;
    }
    Ok(())
}

fn read_segment<'a>(
    segment: &'a str,
    last: bool,
    names: &mut BTreeSet<&'a str>,
) -> Result<(), String> {
    let Some(at) = segment.find('{') else {
        return Ok(());
    };
    if at != 0 {
        return Err("bad wildcard segment (must start with '{')".into());
    }
    let name = segment[1..]
        .strip_suffix('}')
        .ok_or("bad wildcard segment (must end with '}')")?;
    if name == "$" {
        return if last {
            Ok(())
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
    Ok(())
}

/// A path as the router wants it, which begins with a slash as `path` does.
fn clean_path(path: &str) -> String {
    let clean = path::clean(path);
    if path.ends_with('/') && clean != "/" {
        clean + "/"
    } else {
        clean
    }
}

/// What `net/http` answers for a redirect: `answer`, the status, the body and
/// its headers.
pub(crate) fn answer_redirect(
    method: &str,
    target: &str,
    _headers: Vec<&str>,
    to: &str,
    status: &Int,
) -> Vec<String> {
    let answer = |status: i64, body: String| vec!["answer".into(), status.to_string(), body];
    let Ok(from) = Url::parse(target.as_bytes(), false) else {
        return answer(400, "invalid request URL\n".into());
    };
    let to = resolve(&from, to);
    let status = status.saturated();
    let body = match method {
        "GET" => {
            let (to, text) = (html::escape(&to), status_text(status));
            format!("<a href=\"{to}\">{text}</a>.\n\n")
        }
        _ => String::new(),
    };
    let mut out = answer(status, body);
    if matches!(method, "GET" | "HEAD") {
        out.extend(["Content-Type".into(), "text/html; charset=utf-8".into()]);
    }
    let mut location = String::new();
    for b in to.bytes() {
        match b {
            0x80.. => location.push_str(&format!("%{b:x}")),
            _ => location.push(char::from(b)),
        }
    }
    out.extend(["Location".into(), location]);
    out
}

/// Where `to` is from the page at `from`. One with a host is as it was.
fn resolve(from: &Url, to: &str) -> String {
    let parsed = Url::parse(to.as_bytes(), false);
    if !parsed.is_ok_and(|to| to.scheme.is_empty() && to.host.is_empty()) {
        return to.into();
    }
    let mut whole = String::new();
    if !to.starts_with('/') {
        // An escaped path is ASCII.
        let from = String::from_utf8_lossy(&from.escaped_path()).into_owned();
        let from = if from.is_empty() { "/" } else { &from };
        whole.push_str(from.rfind('/').map_or("", |at| &from[..=at]));
    }
    whole.push_str(to);
    let (place, query) = whole.split_at(whole.find('?').unwrap_or(whole.len()));
    let mut cleaned = path::clean(place);
    if place.ends_with('/') && !cleaned.ends_with('/') {
        cleaned.push('/');
    }
    cleaned + query
}

/// A moment as HTTP writes it, in nanoseconds from the start of 1970.
pub(crate) fn format_time(nanos: &Int) -> String {
    write_date(&gotime::instant(nanos), "GMT")
}

/// A moment in the layout of RFC 1123, in the zone it says it is in.
pub(crate) fn write_date(at: &Naive, zone: &str) -> String {
    let (date, time) = (&at.date, &at.time);
    let name = |names: &[&'static str], at: i64| {
        let at = usize::try_from(at).unwrap_or_default();
        names.get(at).copied().unwrap_or_default()
    };
    let sign = if date.year.is_negative() { "-" } else { "" };
    format!(
        "{}, {:02} {} {sign}{:0>4} {:02}:{:02}:{:02} {zone}",
        name(&gotime::DAYS, date.day_of_week()),
        date.day,
        name(&gotime::MONTHS, date.month - 1),
        date.year.abs().to_string(),
        time.hour,
        time.minute,
        time.second,
    )
}

pub(crate) fn parse_time(text: &str) -> Tried<Int, String> {
    let layouts = [gotime::HTTP, gotime::RFC_850, gotime::ANSI_C];
    Tried(gotime::read_any(&layouts, text).map(|at| at.nanos()))
}

/// The words for a status, or nothing for one HTTP does not name.
pub(crate) fn status_text(code: i64) -> &'static str {
    match code {
        100 => "Continue",
        101 => "Switching Protocols",
        102 => "Processing",
        103 => "Early Hints",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        207 => "Multi-Status",
        208 => "Already Reported",
        226 => "IM Used",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        305 => "Use Proxy",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Request Entity Too Large",
        414 => "Request URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Requested Range Not Satisfiable",
        417 => "Expectation Failed",
        418 => "I'm a teapot",
        421 => "Misdirected Request",
        422 => "Unprocessable Entity",
        423 => "Locked",
        424 => "Failed Dependency",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        506 => "Variant Also Negotiates",
        507 => "Insufficient Storage",
        508 => "Loop Detected",
        510 => "Not Extended",
        511 => "Network Authentication Required",
        _ => "",
    }
}
