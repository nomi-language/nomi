//! The cookies of std's `http/host`, as Go's `net/http` reads and writes them
//! (internal/stdhttp/cookies.go).

use nomi_num::Int;
use nomi_text::quote;
use nomi_zones::civil::Naive;

use crate::gotime;
use crate::http::{is_token, trim, write_date};
use crate::value::Tried;

/// How many cookies one header may name.
const MOST: usize = 3000;

/// A cookie, whose thirteen parts and `unparsed` a flat list of text holds.
#[derive(Default)]
pub(crate) struct Cookie<'a> {
    pub(crate) name: &'a str,
    pub(crate) value: &'a str,
    pub(crate) quoted: bool,
    pub(crate) path: &'a str,
    pub(crate) domain: &'a str,
    /// Never the moment Go has for none.
    pub(crate) expires: Option<Naive>,
    pub(crate) raw_expires: &'a str,
    /// Below 0 for a cookie to delete, and 0 for no age.
    pub(crate) max_age: i64,
    pub(crate) secure: bool,
    pub(crate) http_only: bool,
    pub(crate) same_site: &'a str,
    pub(crate) partitioned: bool,
    pub(crate) raw: &'a str,
    pub(crate) unparsed: Vec<&'a str>,
}

impl<'a> Cookie<'a> {
    pub(crate) fn of(parts: &[&'a str]) -> Cookie<'a> {
        let part = |at: usize| parts.get(at).copied().unwrap_or_default();
        let is_true = |at: usize| part(at).eq_ignore_ascii_case("true");
        Cookie {
            name: part(0),
            value: part(1),
            quoted: is_true(2),
            path: part(3),
            domain: part(4),
            expires: Int::parse(part(5)).and_then(|nanos| some_time(gotime::instant(&nanos))),
            raw_expires: part(6),
            max_age: Int::parse(part(7)).map_or(0, |n| n.saturated()),
            secure: is_true(8),
            http_only: is_true(9),
            same_site: part(10),
            partitioned: is_true(11),
            raw: part(12),
            unparsed: parts.get(13..).unwrap_or_default().to_vec(),
        }
    }

    pub(crate) fn parts(&self) -> Vec<String> {
        let max_age = match self.max_age {
            0 => String::new(),
            ..0 => "-1".into(),
            age => age.to_string(),
        };
        let mut parts = vec![
            self.name.into(),
            self.value.into(),
            self.quoted.to_string(),
            self.path.into(),
            self.domain.into(),
            self.expires
                .as_ref()
                .map_or_else(String::new, |at| at.nanos().to_string()),
            self.raw_expires.into(),
            max_age,
            self.secure.to_string(),
            self.http_only.to_string(),
            self.same_site.into(),
            self.partitioned.to_string(),
            self.raw.into(),
        ];
        parts.extend(self.unparsed.iter().copied().map(str::to_owned));
        parts
    }

    /// The value as a header has it, without the octets it cannot.
    fn written_value(&self) -> String {
        let value = only(self.value, in_value);
        if value.contains([' ', ',']) || self.quoted {
            format!("\"{value}\"")
        } else {
            value
        }
    }
}

fn in_value(b: u8) -> bool {
    in_path(b) && b != b'"' && b != b'\\'
}

fn in_path(b: u8) -> bool {
    (0x20..0x7f).contains(&b) && b != b';'
}

/// What of `s` is `kept`, which is all ASCII.
fn only(s: &str, kept: fn(u8) -> bool) -> String {
    s.bytes().filter(|&b| kept(b)).map(char::from).collect()
}

/// The value of a pair, and whether it was in quotes.
fn read_value(raw: &str, may_quote: bool) -> Option<(&str, bool)> {
    let inner = raw.strip_prefix('"').and_then(|raw| raw.strip_suffix('"'));
    let (value, quoted) = match inner {
        Some(inner) if may_quote => (inner, true),
        _ => (raw, false),
    };
    value.bytes().all(in_value).then_some((value, quoted))
}

/// One `name=value`, whose name `clean` may trim.
fn read_pair<'a>(pair: &'a str, clean: fn(&str) -> &str) -> Result<Cookie<'a>, &'static str> {
    let (name, value) = pair
        .split_once('=')
        .ok_or("http: '=' not found in cookie")?;
    let name = clean(name);
    if !is_token(name) {
        return Err("http: invalid cookie name");
    }
    let (value, quoted) = read_value(value, true).ok_or("http: invalid cookie value")?;
    Ok(Cookie {
        name,
        value,
        quoted,
        ..Cookie::default()
    })
}

/// The cookies of a `Cookie` header.
pub(crate) fn parse(text: &str) -> Tried<Vec<Vec<String>>> {
    let pairs: Vec<&str> = text.split(';').collect();
    if pairs.len() > MOST {
        return Tried(Err("http: number of cookies exceeded limit"));
    }
    if pairs.len() == 1 && trim(text).is_empty() {
        return Tried(Err("http: blank cookie"));
    }
    let read = |pair: &str| read_pair(trim(pair), |name| name).map(|cookie| cookie.parts());
    Tried(pairs.into_iter().map(read).collect())
}

/// The cookie of a `Set-Cookie` header.
pub(crate) fn parse_set(text: &str) -> Tried<Vec<String>> {
    Tried(read_set(text).map(|cookie| cookie.parts()))
}

fn read_set(text: &str) -> Result<Cookie<'_>, &'static str> {
    let text_read = trim(text);
    if text_read.is_empty() {
        return Err("http: blank cookie");
    }
    let mut parts = text_read.split(';').map(trim);
    let mut cookie = read_pair(parts.next().unwrap_or_default(), trim)?;
    cookie.raw = text;
    for part in parts.filter(|part| !part.is_empty()) {
        if !set_attribute(&mut cookie, part) {
            cookie.unparsed.push(part);
        }
    }
    Ok(cookie)
}

/// Whether `part` is an attribute, which sets what it names. One whose name
/// is not printable ASCII is ignored.
fn set_attribute<'a>(cookie: &mut Cookie<'a>, part: &'a str) -> bool {
    let (name, value) = part.split_once('=').unwrap_or((part, ""));
    if !name.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return true;
    }
    let Some((value, _)) = read_value(value, false) else {
        return false;
    };
    match &name.to_ascii_lowercase()[..] {
        "samesite" => {
            let named = ["lax", "strict", "none"];
            let named = named.iter().find(|name| name.eq_ignore_ascii_case(value));
            cookie.same_site = named.copied().unwrap_or("default");
        }
        "secure" => cookie.secure = true,
        "httponly" => cookie.http_only = true,
        "domain" => cookie.domain = value,
        "max-age" => match value.parse::<i64>() {
            Ok(0) => cookie.max_age = -1,
            Ok(age) if !value.starts_with('0') => cookie.max_age = age.max(-1),
            _ => return false,
        },
        "expires" => {
            cookie.raw_expires = value;
            let layouts = [gotime::RFC_1123, gotime::COOKIE];
            let at = gotime::read_any(&layouts, value).ok();
            let read = at.is_some();
            cookie.expires = at.and_then(some_time);
            return read;
        }
        "path" => cookie.path = value,
        "partitioned" => cookie.partitioned = true,
        _ => return false,
    }
    true
}

/// A cookie as a `Set-Cookie` header has it, or nothing for one with no name
/// a header can have. What a header cannot have is left out.
pub(crate) fn text(parts: Vec<&str>) -> String {
    let cookie = Cookie::of(&parts);
    if !is_token(cookie.name) {
        return String::new();
    }
    let mut out = format!("{}={}", cookie.name, cookie.written_value());
    let mut attribute = |name: &str, value: &str| {
        out.push_str("; ");
        out.push_str(name);
        out.push_str(value);
    };
    if !cookie.path.is_empty() {
        attribute("Path=", &only(cookie.path, in_path));
    }
    if is_domain(cookie.domain) {
        let domain = cookie.domain;
        attribute("Domain=", domain.strip_prefix('.').unwrap_or(domain));
    }
    if let Some(at) = cookie.expires.filter(can_expire) {
        attribute("Expires=", &write_date(&at, "GMT"));
    }
    match cookie.max_age {
        0 => {}
        ..0 => attribute("Max-Age=0", ""),
        age => attribute("Max-Age=", &age.to_string()),
    }
    if cookie.http_only {
        attribute("HttpOnly", "");
    }
    if cookie.secure {
        attribute("Secure", "");
    }
    match cookie.same_site {
        "none" => attribute("SameSite=None", ""),
        "lax" => attribute("SameSite=Lax", ""),
        "strict" => attribute("SameSite=Strict", ""),
        _ => {}
    }
    if cookie.partitioned {
        attribute("Partitioned", "");
    }
    out
}

/// What is wrong with a cookie, or nothing.
pub(crate) fn check(parts: Vec<&str>) -> String {
    let cookie = Cookie::of(&parts);
    let first = |s: &str, allowed: fn(u8) -> bool, field: &str| {
        let b = s.bytes().find(|&b| !allowed(b))?;
        let b = quote::quote_char(char::from(b));
        Some(format!("http: invalid byte {b} in Cookie.{field}"))
    };
    if !is_token(cookie.name) {
        "http: invalid Cookie.Name".into()
    } else if cookie.expires.is_some_and(|at| !can_expire(&at)) {
        "http: invalid Cookie.Expires".into()
    } else if let Some(wrong) = first(cookie.value, in_value, "Value") {
        wrong
    } else if let Some(wrong) = first(cookie.path, in_path, "Path") {
        wrong
    } else if !cookie.domain.is_empty() && !is_domain(cookie.domain) {
        "http: invalid Cookie.Domain".into()
    } else if cookie.partitioned && !cookie.secure {
        "http: partitioned cookies must be set with Secure".into()
    } else {
        String::new()
    }
}

/// The cookies of a response's `Set-Cookie` headers. One that is none is left
/// out.
pub(crate) fn given<'a>(headers: impl Iterator<Item = &'a str>) -> Vec<Cookie<'a>> {
    let headers: Vec<&str> = headers.collect();
    match headers.len() > MOST {
        true => Vec::new(),
        false => headers.into_iter().flat_map(read_set).collect(),
    }
}

/// The names and the values of a request's `Cookie` headers, without what is
/// no cookie.
pub(crate) fn sent<'a>(headers: impl Iterator<Item = &'a str>) -> Vec<(&'a str, &'a str)> {
    let pairs: Vec<&str> = headers.flat_map(|header| header.split(';')).collect();
    if pairs.len() > MOST {
        return Vec::new();
    }
    let read = |pair: &'a str| {
        let (name, value) = trim(pair).split_once('=').unwrap_or((trim(pair), ""));
        let name = trim(name);
        let (value, _) = read_value(value, true).filter(|_| is_token(name))?;
        Some((name, value))
    };
    pairs.into_iter().filter_map(read).collect()
}

/// A `Cookie` header with one more cookie.
pub(crate) fn add(existing: &str, parts: Vec<&str>) -> String {
    Cookie::of(&parts).added(existing)
}

impl Cookie<'_> {
    /// A `Cookie` header with this cookie too, whose name is written as it is
    /// but for its line ends.
    pub(crate) fn added(&self, existing: &str) -> String {
        let name = self.name.replace(['\n', '\r'], "-");
        let pair = format!("{name}={}", self.written_value());
        if existing.is_empty() {
            pair
        } else {
            format!("{existing}; {pair}")
        }
    }
}

/// Dates before 1601 are none that a browser reads.
fn can_expire(at: &Naive) -> bool {
    at.date.year >= Int::from(1601i64)
}

fn some_time(at: Naive) -> Option<Naive> {
    (!gotime::is_zero(&at)).then_some(at)
}

/// Whether a cookie may name this domain: a host's name, with a dot before it
/// or none, or an IPv4 address.
fn is_domain(s: &str) -> bool {
    is_domain_name(s) || crate::url::check_ipv4(s.as_bytes()).is_ok()
}

fn is_domain_name(s: &str) -> bool {
    if s.is_empty() || s.len() > 255 {
        return false;
    }
    let s = s.strip_prefix('.').unwrap_or(s);
    let mut labels = s.split('.').peekable();
    let mut lettered = false;
    while let Some(label) = labels.next() {
        let allowed = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
        // One dot may end the name.
        let empty = label.is_empty() && (labels.peek().is_some() || !lettered);
        let dashed = label.starts_with('-') || label.ends_with('-');
        if empty || dashed || label.len() > 63 || !label.bytes().all(allowed) {
            return false;
        }
        lettered |= label.bytes().any(|b| b.is_ascii_alphabetic());
    }
    lettered
}
