//! std's `url/host`: a URL read, written, joined and resolved, and a query's
//! escapes, as Go's `net/url` does them (rt/url.go, rt/encoding.go).
//!
//! A `Url` crosses as a list of its parts ([`Url::of`]). An unescaped part
//! may hold any bytes, and Go's Strings hold them too. A String of this
//! engine is UTF-8, so a part that is not is `Unsupported`.

use nomi_rt::Halt;
use nomi_text::quote::quote;

use crate::fault;
use crate::text::utf8;
use crate::value::Tried;

/// What is written escaped, each kind with characters of its own that need
/// none (net/url's encoding_table.go).
#[derive(Clone, Copy, PartialEq)]
enum Within {
    Path,
    Segment,
    User,
    Query,
    Fragment,
    Host,
    Zone,
}

impl Within {
    fn takes(self, b: u8) -> bool {
        let own: &[u8] = match self {
            Within::Path => b"$&+,/:;=@",
            Within::Segment => b"$&+:=@",
            Within::User => b"$&+,;=",
            Within::Query => b"",
            Within::Fragment => b"!$&()*+,/:;=?@",
            Within::Host | Within::Zone => b"!\"$&'()*+,:;<=>[]",
        };
        b.is_ascii_alphanumeric() || b"-._~".contains(&b) || own.contains(&b)
    }
}

fn escape(s: &[u8], within: Within) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &b in s {
        if within.takes(b) {
            out.push(b);
        } else if b == b' ' && within == Within::Query {
            out.push(b'+');
        } else {
            out.extend(format!("%{b:02X}").bytes());
        }
    }
    out
}

/// What cannot be unescaped.
enum Bad {
    /// A percent sign and what follows it.
    Escape(Vec<u8>),
    /// A character no host name has.
    Host(u8),
}

impl Bad {
    fn message(&self) -> String {
        match self {
            Bad::Escape(text) => format!("invalid URL escape {}", quote(text)),
            Bad::Host(b) => format!("invalid character {} in host name", quote(&[*b])),
        }
    }
}

fn unescape(s: &[u8], within: Within) -> Result<Vec<u8>, Bad> {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s;
    while let Some((&b, tail)) = rest.split_first() {
        let host = matches!(within, Within::Host | Within::Zone);
        if b == b'%' {
            let text = &rest[..rest.len().min(3)];
            let bad = || Bad::Escape(text.into());
            let byte = hex_byte(text).ok_or_else(bad)?;
            // A host's name has escapes only for what is not ASCII, and its
            // zone also for what a host's name takes, and a space.
            let allowed = match within {
                Within::Host => byte >= 0x80,
                Within::Zone => byte == b' ' || Within::Host.takes(byte),
                _ => true,
            };
            if !allowed && text != b"%25" {
                return Err(bad());
            }
            out.push(byte);
            rest = &rest[3..];
            continue;
        }
        if host && b.is_ascii() && !within.takes(b) {
            return Err(Bad::Host(b));
        }
        let space = b == b'+' && within == Within::Query;
        out.push(if space { b' ' } else { b });
        rest = tail;
    }
    Ok(out)
}

/// A path or a part of one unescaped, or as it was when it does not unescape.
pub(crate) fn unescaped_segment(s: &[u8]) -> Vec<u8> {
    unescape(s, Within::Segment).unwrap_or_else(|_| s.into())
}

/// The byte `%XX` stands for.
fn hex_byte(text: &[u8]) -> Option<u8> {
    let &[b'%', high, low] = text else {
        return None;
    };
    let digit = |b: u8| char::from(b).to_digit(16);
    Some((digit(high)? * 16 + digit(low)?) as u8)
}

/// `s` up to the first `at`, and what is after it.
fn cut(s: &[u8], at: u8) -> (&[u8], Option<&[u8]>) {
    match s.iter().position(|&b| b == at) {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    }
}

/// Go's `url.URL`.
#[derive(Clone, Default)]
pub(crate) struct Url {
    pub(crate) scheme: Vec<u8>,
    pub(crate) opaque: Vec<u8>,
    /// The name, and the password when there is one.
    pub(crate) user: Option<(Vec<u8>, Option<Vec<u8>>)>,
    pub(crate) host: Vec<u8>,
    pub(crate) path: Vec<u8>,
    /// The path as it was escaped, when that is not how [`escape`] does it.
    raw_path: Vec<u8>,
    force_query: bool,
    pub(crate) raw_query: Vec<u8>,
    pub(crate) fragment: Vec<u8>,
    raw_fragment: Vec<u8>,
    omit_host: bool,
}

const PARTS: usize = 14;

impl Url {
    fn of(parts: Vec<&str>) -> Result<Url, Halt> {
        let count = parts.len();
        let parts: [&str; PARTS] = parts.try_into().map_err(|_| {
            let what = format!("url: a Url crossed with {count} parts, not {PARTS}");
            fault(what)
        })?;
        let [scheme, opaque, has_user, user, has_password, password, host, path, raw_path, force_query, raw_query, fragment, raw_fragment, omit_host] =
            parts;
        let password = (!has_password.is_empty()).then(|| password.into());
        let named = !has_user.is_empty() || password.is_some();
        Ok(Url {
            scheme: scheme.into(),
            opaque: opaque.into(),
            user: named.then(|| (user.into(), password)),
            host: host.into(),
            path: path.into(),
            raw_path: raw_path.into(),
            force_query: !force_query.is_empty(),
            raw_query: raw_query.into(),
            fragment: fragment.into(),
            raw_fragment: raw_fragment.into(),
            omit_host: !omit_host.is_empty(),
        })
    }

    /// One that is a path, escaped already, and a query.
    pub(crate) fn of_path(escaped: &str, query: &[u8]) -> Url {
        let mut url = Url {
            path: unescaped_segment(escaped.as_bytes()),
            raw_query: query.into(),
            ..Url::default()
        };
        url.raw_path = escaped.into();
        url
    }

    fn parts(self) -> Result<Vec<String>, Halt> {
        let flag = |set: bool| if set { b"1".to_vec() } else { Vec::new() };
        let has_user = self.user.is_some();
        let (user, password) = self.user.unwrap_or_default();
        let parts: [Vec<u8>; PARTS] = [
            self.scheme,
            self.opaque,
            flag(has_user),
            user,
            flag(password.is_some()),
            password.unwrap_or_default(),
            self.host,
            self.path,
            self.raw_path,
            flag(self.force_query),
            self.raw_query,
            self.fragment,
            self.raw_fragment,
            flag(self.omit_host),
        ];
        parts.into_iter().map(utf8).collect()
    }

    /// Reads a URL. A `request`'s is absolute or begins with `/`, and has no
    /// fragment.
    pub(crate) fn parse(s: &[u8], request: bool) -> Result<Url, String> {
        let (s, fragment) = if request { (s, None) } else { cut(s, b'#') };
        let mut url = Url::parse_reference(s, request)?;
        if let Some(fragment) = fragment {
            url.fragment = unescape(fragment, Within::Fragment).map_err(|e| e.message())?;
            if escape(&url.fragment, Within::Fragment) != fragment {
                url.raw_fragment = fragment.into();
            }
        }
        Ok(url)
    }

    fn parse_reference(s: &[u8], request: bool) -> Result<Url, String> {
        if s.iter().any(u8::is_ascii_control) {
            return Err("net/url: invalid control character in URL".into());
        }
        if s.is_empty() && request {
            return Err("empty url".into());
        }
        let mut url = Url::default();
        if s == b"*" {
            url.path = s.into();
            return Ok(url);
        }
        let (scheme, rest) = split_scheme(s)?;
        url.scheme = scheme.to_ascii_lowercase();
        let schemed = !scheme.is_empty();
        let (rest, query) = cut(rest, b'?');
        // A question mark with nothing after it is kept.
        url.force_query = query.is_some_and(<[u8]>::is_empty);
        url.raw_query = query.unwrap_or_default().into();
        if !rest.starts_with(b"/") {
            if schemed {
                url.opaque = rest.into();
                return Ok(url);
            }
            if request {
                return Err("invalid URI for request".into());
            }
            if cut(rest, b'/').0.contains(&b':') {
                return Err("first path segment in URL cannot contain colon".into());
            }
        }
        let mut path = rest;
        let hosted = schemed || !request && !rest.starts_with(b"///");
        if let Some(rest) = rest.strip_prefix(b"//").filter(|_| hosted) {
            let end = rest.iter().position(|&b| b == b'/').unwrap_or(rest.len());
            let (authority, after) = rest.split_at(end);
            url.set_authority(authority)?;
            path = after;
        } else if schemed && rest.starts_with(b"/") {
            url.omit_host = true;
        }
        url.set_path(path).map_err(|e| e.message())?;
        Ok(url)
    }

    fn set_authority(&mut self, authority: &[u8]) -> Result<(), String> {
        let Some(at) = authority.iter().rposition(|&b| b == b'@') else {
            self.host = parse_host(&self.scheme, authority)?;
            return Ok(());
        };
        self.host = parse_host(&self.scheme, &authority[at + 1..])?;
        let user = &authority[..at];
        let valid = |b: &u8| b.is_ascii_alphanumeric() || b"-._:~!$&'()*+,;=%@".contains(b);
        if !user.iter().all(valid) {
            return Err("net/url: invalid userinfo".into());
        }
        let read = |s| unescape(s, Within::User).map_err(|e| e.message());
        let (name, password) = cut(user, b':');
        self.user = Some((read(name)?, password.map(read).transpose()?));
        Ok(())
    }

    /// Takes a path that is escaped already.
    fn set_path(&mut self, escaped: &[u8]) -> Result<(), Bad> {
        self.path = unescape(escaped, Within::Path)?;
        let usual = escape(&self.path, Within::Path) == escaped;
        self.raw_path = if usual { &[] } else { escaped }.into();
        Ok(())
    }

    pub(crate) fn escaped_path(&self) -> Vec<u8> {
        let escaped = still_escapes(&self.raw_path, &self.path, Within::Path);
        // A path that is only a star is a request to a server as a whole.
        escaped.unwrap_or_else(|| match &self.path[..] {
            b"*" => b"*".into(),
            path => escape(path, Within::Path),
        })
    }

    fn escaped_fragment(&self) -> Vec<u8> {
        still_escapes(&self.raw_fragment, &self.fragment, Within::Fragment)
            .unwrap_or_else(|| escape(&self.fragment, Within::Fragment))
    }

    pub(crate) fn format(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if !self.scheme.is_empty() {
            out.extend(&self.scheme);
            out.push(b':');
        }
        if self.opaque.is_empty() {
            self.write_place(&mut out);
        } else {
            out.extend(&self.opaque);
        }
        self.write_query(&mut out);
        if !self.fragment.is_empty() {
            out.push(b'#');
            out.extend(self.escaped_fragment());
        }
        out
    }

    /// Writes the host, who asks it, and the path.
    fn write_place(&self, out: &mut Vec<u8>) {
        let placed = !self.host.is_empty() || self.user.is_some();
        let omitted = self.omit_host && !placed;
        if placed || !self.scheme.is_empty() && !omitted && !self.path.is_empty() {
            out.extend(b"//");
        }
        if let Some((name, password)) = &self.user {
            out.extend(escape(name, Within::User));
            if let Some(password) = password {
                out.push(b':');
                out.extend(escape(password, Within::User));
            }
            out.push(b'@');
        }
        out.extend(escape(&self.host, Within::Host));
        let path = self.escaped_path();
        let mut path = &path[..];
        // A path that begins with two slashes would read as a host, one with
        // a colon as a scheme, and one with no slash as more of the host.
        if omitted && path.starts_with(b"//") {
            out.extend(b"%2F");
            path = &path[1..];
        }
        if !path.is_empty() && !path.starts_with(b"/") && !self.host.is_empty() {
            out.push(b'/');
        }
        if out.is_empty() && cut(path, b'/').0.contains(&b':') {
            out.extend(b"./");
        }
        out.extend(path);
    }

    fn write_query(&self, out: &mut Vec<u8>) {
        if self.force_query || !self.raw_query.is_empty() {
            out.push(b'?');
            out.extend(&self.raw_query);
        }
    }

    pub(crate) fn request_uri(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.opaque.starts_with(b"//") {
            out.extend(&self.scheme);
            out.push(b':');
        }
        if self.opaque.is_empty() {
            out.extend(self.escaped_path());
        } else {
            out.extend(&self.opaque);
        }
        if out.is_empty() {
            out.push(b'/');
        }
        self.write_query(&mut out);
        out
    }

    /// The host's name, out of its brackets, and its port.
    pub(crate) fn host_and_port(&self) -> (&[u8], &[u8]) {
        let host = &self.host[..];
        let colon = host.iter().rposition(|&b| b == b':');
        let colon = colon.filter(|&i| is_port(&host[i..]));
        let (host, port) = match colon {
            Some(i) => (&host[..i], &host[i + 1..]),
            None => (host, &[][..]),
        };
        let inner = host.strip_prefix(b"[").and_then(|h| h.strip_suffix(b"]"));
        (inner.unwrap_or(host), port)
    }

    /// `reference` as this URL's page would follow it (RFC 3986, 5.2).
    pub(crate) fn resolve(&self, reference: &Url) -> Url {
        let mut url = reference.clone();
        if reference.scheme.is_empty() {
            url.scheme = self.scheme.clone();
        }
        let placed = !reference.host.is_empty() || reference.user.is_some();
        let set = |url: &mut Url, path: Vec<u8>| {
            // The path was escaped by this module, so it unescapes.
            let _ = url.set_path(&path);
        };
        if !reference.scheme.is_empty() || placed {
            set(&mut url, resolve_path(&reference.escaped_path(), b""));
            return url;
        }
        if !reference.opaque.is_empty() {
            url.path = Vec::new();
            return url;
        }
        if reference.path.is_empty() {
            if !reference.force_query && reference.raw_query.is_empty() {
                url.raw_query = self.raw_query.clone();
                if reference.fragment.is_empty() {
                    url.fragment = self.fragment.clone();
                    url.raw_fragment = self.raw_fragment.clone();
                }
            }
            if !self.opaque.is_empty() {
                url.opaque = self.opaque.clone();
                return url;
            }
        }
        url.host = self.host.clone();
        url.user = self.user.clone();
        let path = resolve_path(&self.escaped_path(), &reference.escaped_path());
        set(&mut url, path);
        url
    }

    /// This URL with `segments` after its path, cleaned of `.` and `..`. One
    /// that does not unescape leaves the path as it was.
    fn join(mut self, segments: &[&str]) -> Url {
        let path = self.escaped_path();
        let rooted = path.starts_with(b"/");
        let mut all = if rooted { Vec::new() } else { b"/".to_vec() };
        all.extend(path);
        for segment in segments {
            all.push(b'/');
            all.extend(segment.bytes());
        }
        let mut kept: Vec<&[u8]> = Vec::new();
        for segment in all.split(|&b| b == b'/') {
            match segment {
                b"" | b"." => {}
                b".." => drop(kept.pop()),
                _ => kept.push(segment),
            }
        }
        let mut joined = if rooted { b"/".to_vec() } else { Vec::new() };
        joined.extend(kept.join(&b'/'));
        let ends = match segments.last() {
            Some(last) => last.ends_with('/'),
            None => all.ends_with(b"/"),
        };
        if ends && !joined.ends_with(b"/") {
            joined.push(b'/');
        }
        let mut url = self.clone();
        if url.set_path(&joined).is_ok() {
            self = url;
        }
        self
    }
}

/// `raw` when it is still a way to escape `plain`.
fn still_escapes(raw: &[u8], plain: &[u8], within: Within) -> Option<Vec<u8>> {
    // More than `escape` leaves alone may stand as it is.
    let valid = |&b: &u8| b"!$&'()*+,;=:@[]%".contains(&b) || within.takes(b);
    let same = !raw.is_empty()
        && raw.iter().all(valid)
        && unescape(raw, within).is_ok_and(|unescaped| unescaped == plain);
    same.then(|| raw.into())
}

/// The scheme before the first colon, when what is there is one.
fn split_scheme(s: &[u8]) -> Result<(&[u8], &[u8]), String> {
    let in_scheme = |&b: &u8| b.is_ascii_alphanumeric() || b"+-.".contains(&b);
    let end = s.iter().position(|b| !in_scheme(b)).unwrap_or(s.len());
    if s.get(end) != Some(&b':') {
        return Ok((b"", s));
    }
    match s[0] {
        b':' => Err("missing protocol scheme".into()),
        first if first.is_ascii_alphabetic() => Ok((&s[..end], &s[end + 1..])),
        _ => Ok((b"", s)),
    }
}

/// Whether this is nothing, or a colon and any number of digits.
fn is_port(s: &[u8]) -> bool {
    match s.split_first() {
        None => true,
        Some((&colon, digits)) => colon == b':' && digits.iter().all(u8::is_ascii_digit),
    }
}

fn check_port(s: &[u8]) -> Result<(), String> {
    if is_port(s) {
        Ok(())
    } else {
        Err(format!("invalid port {} after host", quote(s)))
    }
}

fn parse_host(scheme: &[u8], host: &[u8]) -> Result<Vec<u8>, String> {
    let read = |s, within| unescape(s, within).map_err(|e| e.message());
    match host.iter().rposition(|&b| b == b'[') {
        Some(0) => {}
        Some(_) => return Err("invalid IP-literal".into()),
        None => {
            let mut colons = (0..host.len()).filter(|&i| host[i] == b':');
            if let Some(first) = colons.next() {
                // A web address has one colon. Another scheme's may have more.
                let web = matches!(scheme, b"http" | b"https");
                let last = colons.next_back().filter(|_| !web);
                check_port(&host[last.unwrap_or(first)..])?;
            }
            return read(host, Within::Host);
        }
    }
    let close = host.iter().rposition(|&b| b == b']');
    let close = close.ok_or("missing ']' in host")?;
    let (address, port) = (&host[1..close], &host[close + 1..]);
    check_port(port)?;
    let port = read(port, Within::Host)?;
    let zone = address.windows(3).position(|w| w == b"%25");
    let (address, zone) = address.split_at(zone.unwrap_or(address.len()));
    let mut address = read(address, Within::Host)?;
    address.extend(read(zone, Within::Zone)?);
    check_address(&address)?;
    Ok([b"[", &address[..], b"]", &port].concat())
}

/// Checks that `s` is an IPv6 address, with a zone or without. The error is
/// Go's `netip.ParseAddr`'s.
fn check_address(s: &[u8]) -> Result<(), String> {
    let wrong = |(why, at): (&str, &[u8])| {
        let at = match at {
            [] => String::new(),
            at => format!(" (at {})", quote(at)),
        };
        format!("invalid host: ParseAddr({}): {why}{at}", quote(s))
    };
    match s.iter().find(|b| b".:%".contains(b)) {
        None => Err(wrong(("unable to parse IP", b""))),
        Some(b'.') => {
            check_ipv4(s).map_err(wrong)?;
            Err("invalid IP-literal".into())
        }
        Some(b':') => check_ipv6(s).map_err(wrong),
        Some(_) => Err(wrong(("missing IPv6 address", b""))),
    }
}

/// Why a text is no address, and from where on.
type Wrong<'a> = (&'static str, &'a [u8]);

pub(crate) fn check_ipv4(s: &[u8]) -> Result<(), Wrong<'_>> {
    let (mut value, mut digits, mut dots) = (0, 0, 0);
    for (i, &b) in s.iter().enumerate() {
        match b {
            b'0'..=b'9' => {
                if digits == 1 && value == 0 {
                    return Err(("IPv4 field has octet with leading zero", b""));
                }
                value = value * 10 + u32::from(b - b'0');
                digits += 1;
                if value > 255 {
                    return Err(("IPv4 field has value >255", b""));
                }
            }
            b'.' if digits == 0 || i == s.len() - 1 => {
                return Err(("IPv4 field must have at least one digit", &s[i..]));
            }
            b'.' if dots == 3 => return Err(("IPv4 address too long", b"")),
            b'.' => {
                dots += 1;
                (value, digits) = (0, 0);
            }
            _ => return Err(("unexpected character", &s[i..])),
        }
    }
    if dots < 3 {
        return Err(("IPv4 address too short", b""));
    }
    Ok(())
}

fn check_ipv6(whole: &[u8]) -> Result<(), Wrong<'_>> {
    const BYTES: usize = 16;
    let (mut s, zone) = cut(whole, b'%');
    if zone.is_some_and(<[u8]>::is_empty) {
        return Err(("zone must be a non-empty string", b""));
    }
    let mut ellipsis = false;
    if let Some(rest) = s.strip_prefix(b"::") {
        ellipsis = true;
        s = rest;
        if s.is_empty() {
            return Ok(());
        }
    }
    let mut read = 0;
    while read < BYTES {
        let digits = s.iter().take_while(|b| b.is_ascii_hexdigit()).count();
        if digits > 4 {
            return Err(("each group must have 4 or less digits", s));
        }
        if digits == 0 {
            return Err(("each colon-separated field must have at least one digit", s));
        }
        if s.get(digits) == Some(&b'.') {
            if !ellipsis && read != BYTES - 4 {
                return Err((
                    "embedded IPv4 address must replace the final 2 fields of the address",
                    s,
                ));
            }
            if read + 4 > BYTES {
                return Err((
                    "too many hex fields to fit an embedded IPv4 at the end of the address",
                    s,
                ));
            }
            check_ipv4(s)?;
            s = b"";
            read += 4;
            break;
        }
        read += 2;
        s = &s[digits..];
        match s {
            [] => break,
            [b':'] => return Err(("colon must be followed by more characters", s)),
            [b':', b':', rest @ ..] => {
                if ellipsis {
                    return Err(("multiple :: in address", &s[1..]));
                }
                ellipsis = true;
                s = rest;
                if s.is_empty() {
                    break;
                }
            }
            [b':', rest @ ..] => s = rest,
            _ => return Err(("unexpected character, want colon", s)),
        }
    }
    if !s.is_empty() {
        return Err(("trailing garbage after address", s));
    }
    match (read < BYTES, ellipsis) {
        (true, false) => Err(("address string too short", b"")),
        (false, true) => Err(("the :: must expand to at least one field of zeros", b"")),
        _ => Ok(()),
    }
}

/// `reference`'s path from `base`'s, without `.` and `..` (RFC 3986, 5.2.4).
/// Both are escaped.
fn resolve_path(base: &[u8], reference: &[u8]) -> Vec<u8> {
    let full = match reference {
        [] => base.to_vec(),
        [b'/', ..] => reference.to_vec(),
        _ => {
            let directory = base.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1);
            [&base[..directory], reference].concat()
        }
    };
    if full.is_empty() {
        return full;
    }
    let mut out = b"/".to_vec();
    let mut first = true;
    let mut last: &[u8] = b"";
    for segment in full.split(|&b| b == b'/') {
        last = segment;
        match segment {
            b"." => first = false,
            b".." => {
                let parent = out[1..].iter().rposition(|&b| b == b'/');
                out.truncate(parent.map_or(1, |i| i + 1));
                first = out.len() == 1;
            }
            _ => {
                if !first {
                    out.push(b'/');
                }
                out.extend(segment);
                first = false;
            }
        }
    }
    if matches!(last, b"." | b"..") {
        out.push(b'/');
    }
    // The slash the walk began with, when the path has its own.
    if out.get(1) == Some(&b'/') {
        out.remove(0);
    }
    out
}

// The host functions.

pub(crate) fn escape_query(s: &str) -> Result<String, Halt> {
    utf8(escape(s.as_bytes(), Within::Query))
}

pub(crate) fn escape_segment(s: &str) -> Result<String, Halt> {
    utf8(escape(s.as_bytes(), Within::Segment))
}

pub(crate) fn escape_fragment(s: &str) -> Result<String, Halt> {
    utf8(escape(s.as_bytes(), Within::Fragment))
}

pub(crate) fn unescape_query(s: &str) -> Tried<String, String> {
    unescape_text(s, Within::Query)
}

pub(crate) fn unescape_segment(s: &str) -> Tried<String, String> {
    unescape_text(s, Within::Segment)
}

fn unescape_text(s: &str, within: Within) -> Tried<String, String> {
    Tried(match unescape(s.as_bytes(), within) {
        Ok(bytes) => {
            String::from_utf8(bytes).map_err(|_| "the unescaped text is not valid UTF-8".into())
        }
        Err(Bad::Escape(text)) => Err(format!("invalid percent escape {}", quote(&text))),
        Err(bad) => Err(bad.message()),
    })
}

pub(crate) fn parse(s: &str, request: bool) -> Result<Tried<Vec<String>, String>, Halt> {
    let url = Url::parse(s.as_bytes(), request);
    Ok(Tried(match url {
        Ok(url) => Ok(url.parts()?),
        Err(why) => Err(why),
    }))
}

pub(crate) fn format(parts: Vec<&str>) -> Result<String, Halt> {
    utf8(Url::of(parts)?.format())
}

/// The URL as text, with `xxxxx` for its password.
pub(crate) fn redacted(parts: Vec<&str>) -> Result<String, Halt> {
    let mut url = Url::of(parts)?;
    if let Some((_, Some(password))) = &mut url.user {
        *password = b"xxxxx".into();
    }
    utf8(url.format())
}

pub(crate) fn escaped_path(parts: Vec<&str>) -> Result<String, Halt> {
    utf8(Url::of(parts)?.escaped_path())
}

pub(crate) fn escaped_fragment(parts: Vec<&str>) -> Result<String, Halt> {
    utf8(Url::of(parts)?.escaped_fragment())
}

pub(crate) fn request_uri(parts: Vec<&str>) -> Result<String, Halt> {
    utf8(Url::of(parts)?.request_uri())
}

pub(crate) fn hostname(parts: Vec<&str>) -> Result<String, Halt> {
    utf8(Url::of(parts)?.host_and_port().0.into())
}

pub(crate) fn port(parts: Vec<&str>) -> Result<String, Halt> {
    utf8(Url::of(parts)?.host_and_port().1.into())
}

pub(crate) fn resolve(base: Vec<&str>, reference: Vec<&str>) -> Result<Vec<String>, Halt> {
    Url::of(base)?.resolve(&Url::of(reference)?).parts()
}

pub(crate) fn join(parts: Vec<&str>, segments: Vec<&str>) -> Result<Vec<String>, Halt> {
    Url::of(parts)?.join(&segments).parts()
}

/// A query's pairs, and the first thing wrong with it. A pair that is wrong
/// is left out.
fn read_query(query: &str) -> (Vec<Vec<u8>>, Option<String>) {
    let (mut pairs, mut wrong) = (Vec::new(), None);
    for pair in query.as_bytes().split(|&b| b == b'&') {
        if pair.contains(&b';') {
            wrong.get_or_insert_with(|| "invalid semicolon separator in query".into());
            continue;
        }
        if pair.is_empty() {
            continue;
        }
        let (key, value) = cut(pair, b'=');
        let read = |s| unescape(s, Within::Query);
        match read(key).and_then(|key| Ok([key, read(value.unwrap_or_default())?])) {
            Ok(pair) => pairs.extend(pair),
            Err(bad) => {
                wrong.get_or_insert_with(|| bad.message());
            }
        }
    }
    (pairs, wrong)
}

/// The keys and values of a query, each key before its value.
pub(crate) fn query_pairs(query: &str) -> Result<Vec<String>, Halt> {
    read_query(query).0.into_iter().map(utf8).collect()
}

/// The first thing wrong with a query, or "".
pub(crate) fn query_error(query: &str) -> String {
    read_query(query).1.unwrap_or_default()
}

pub(crate) fn query_encode(pairs: Vec<&str>) -> Result<String, Halt> {
    let mut out = Vec::new();
    for pair in pairs.chunks_exact(2) {
        if !out.is_empty() {
            out.push(b'&');
        }
        out.extend(escape(pair[0].as_bytes(), Within::Query));
        out.push(b'=');
        out.extend(escape(pair[1].as_bytes(), Within::Query));
    }
    utf8(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 3986, 5.4.
    #[test]
    fn resolves_the_rfcs_examples() {
        let base = Url::parse(b"http://a/b/c/d;p?q", false).unwrap();
        for (reference, want) in [
            ("g:h", "g:h"),
            ("g", "http://a/b/c/g"),
            ("/g", "http://a/g"),
            ("//g", "http://g"),
            ("?y", "http://a/b/c/d;p?y"),
            ("#s", "http://a/b/c/d;p?q#s"),
            ("", "http://a/b/c/d;p?q"),
            ("..", "http://a/b/"),
            ("../../../g", "http://a/g"),
            ("g/../h", "http://a/b/c/h"),
        ] {
            let reference = Url::parse(reference.as_bytes(), false).unwrap();
            let got = String::from_utf8(base.resolve(&reference).format());
            assert_eq!(got.as_deref(), Ok(want));
        }
    }

    #[test]
    fn a_part_that_is_no_utf_8_is_not_answered() {
        let halt = parse("/%ff", false).err();
        assert!(matches!(halt, Some(Halt::Unsupported(_))), "{halt:?}");
    }
}
