//! The proxies a client goes through: which one a request takes, and how one
//! is asked for a connection to somewhere else.

use std::borrow::Cow;
use std::io::ErrorKind;
use std::net::IpAddr;
use std::sync::OnceLock;
use std::task::Waker;

use nomi_rt::Shared;

use crate::ask::Outside;
use crate::connection::{wall_clock, Line, Put, Way};
use crate::encoding::base64_encode;
use crate::flight::failure;
use crate::http::split_address;
use crate::http1::{read_response, request_head, Encoding, Outgoing, Response};
use crate::inbox::Inbox;
use crate::reply::drop_header;
use crate::url::{ascii_host, Url};

/// How long a proxy has to answer a CONNECT.
const ANSWERS: i64 = 60_000_000_000;

/// What a client says of its proxy.
#[derive(Clone)]
pub(crate) enum Proxy {
    None,
    /// The one that the environment names, if it names any.
    Environment,
    Given(Shared<Url>),
}

impl Proxy {
    /// The proxy of a request to `url`, whose host and port are the other two.
    pub(crate) fn of(
        &self,
        url: &Url,
        host: &str,
        port: &str,
    ) -> Result<Option<Shared<Url>>, String> {
        static NAMED: OnceLock<Named> = OnceLock::new();
        match self {
            Proxy::None => Ok(None),
            Proxy::Given(proxy) => Ok(Some(proxy.clone())),
            Proxy::Environment => NAMED.get_or_init(Named::read).proxy(url, host, port),
        }
    }
}

/// What the environment says of proxies.
#[derive(Default)]
struct Named {
    http: Option<Shared<Url>>,
    https: Option<Shared<Url>>,
    /// Where none is used.
    except: String,
    is_cgi: bool,
}

impl Named {
    fn read() -> Named {
        let value = |names: &[&str]| {
            let mut values = names.iter().filter_map(|name| std::env::var(name).ok());
            values.find(|value| !value.is_empty()).unwrap_or_default()
        };
        Named {
            http: named(&value(&["HTTP_PROXY", "http_proxy"])),
            https: named(&value(&["HTTPS_PROXY", "https_proxy"])),
            except: value(&["NO_PROXY", "no_proxy"]),
            is_cgi: !value(&["REQUEST_METHOD"]).is_empty(),
        }
    }

    fn proxy(&self, url: &Url, host: &str, port: &str) -> Result<Option<Shared<Url>>, String> {
        let proxy = match &url.scheme[..] {
            "https" => &self.https,
            "http" if self.http.is_some() && self.is_cgi => {
                let why = "refusing to use HTTP_PROXY value in CGI environment; \
                           see golang.org/s/cgihttpproxy";
                return Err(why.into());
            }
            "http" => &self.http,
            _ => &None,
        };
        let is_used = proxy.is_some() && !is_excepted(&self.except, host, port);
        Ok(proxy.clone().filter(|_| is_used))
    }
}

/// The proxy of a variable, which is a URL or a host.
fn named(proxy: &str) -> Option<Shared<Url>> {
    if proxy.is_empty() {
        return None;
    }
    let parse = |url: &str| Url::parse(url, false).ok().map(Url::in_ascii);
    let is_whole = |url: &Url| !url.scheme.is_empty() && !url.host.is_empty();
    let url = match parse(proxy) {
        Some(url) if is_whole(&url) => Some(url),
        url => parse(&format!("http://{proxy}")).or(url),
    };
    url.map(Shared::new)
}

/// Whether `except`, a `NO_PROXY`, or its being this machine keeps a host from
/// the proxy.
fn is_excepted(except: &str, host: &str, port: &str) -> bool {
    let ip = host.parse::<IpAddr>().ok().map(|ip| ip.to_canonical());
    if host == "localhost" || ip.is_some_and(|ip| ip.is_loopback()) {
        return true;
    }
    let host = host.trim().to_lowercase();
    except.split(',').any(|entry| {
        let entry = entry.trim().to_lowercase();
        if entry == "*" {
            return true;
        }
        if let Some((net, bits)) = network(&entry) {
            return ip.is_some_and(|ip| is_within(ip, net, bits));
        }
        let entry = ascii_host(&entry).unwrap_or(Cow::Borrowed(&entry));
        let (name, at) = split_address(&entry).unwrap_or((&entry, ""));
        if name.is_empty() || !(at.is_empty() || at == port) {
            return false;
        }
        match (name.parse::<IpAddr>(), ip) {
            (Ok(named), _) => ip == Some(named.to_canonical()),
            (Err(_), Some(_)) => false,
            (Err(_), None) => {
                let under = name.strip_prefix('*').filter(|n| n.starts_with('.'));
                let name = under.unwrap_or(name);
                match name.starts_with('.') {
                    true => host.ends_with(name),
                    false => host == name || host.ends_with(&format!(".{name}")),
                }
            }
        }
    })
}

/// The network of an address with the length of its prefix.
fn network(entry: &str) -> Option<(IpAddr, u32)> {
    let (ip, bits) = entry.split_once('/')?;
    let ip: IpAddr = ip.parse().ok()?;
    let most = if ip.is_ipv4() { 32 } else { 128 };
    let is_number = bits.bytes().all(|b| b.is_ascii_digit());
    let bits = bits
        .parse()
        .ok()
        .filter(|&bits| is_number && bits <= most)?;
    Some((ip, bits))
}

fn is_within(ip: IpAddr, net: IpAddr, bits: u32) -> bool {
    let whole = |ip: IpAddr| match ip {
        IpAddr::V4(ip) => (u128::from(ip.to_bits()) << 96, true),
        IpAddr::V6(ip) => (ip.to_bits(), false),
    };
    // A net of IPv4 that IPv6 carries is one of IPv4.
    let (net, bits) = match (net.to_canonical(), net.is_ipv4()) {
        (v4 @ IpAddr::V4(_), false) if bits >= 96 => (v4, bits - 96),
        _ => (net, bits),
    };
    let ((ip, is_v4), (net, of_v4)) = (whole(ip), whole(net));
    is_v4 == of_v4 && (ip ^ net).checked_shr(128 - bits).unwrap_or(0) == 0
}

pub(crate) fn is_socks(proxy: &Url) -> bool {
    matches!(&proxy.scheme[..], "socks5" | "socks5h")
}

/// The header that says who asks, of the user in a URL.
pub(crate) fn basic(url: &Url) -> Option<String> {
    let (name, password) = url.user.as_ref()?;
    let password = password.as_deref().unwrap_or_default();
    let who = base64_encode(format!("{name}:{password}").as_bytes(), true);
    Some(format!("Basic {who}"))
}

/// Why a proxy opens no connection.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Closed {
    Late,
    Said(String),
}

impl Closed {
    fn of(line: &Line, way: &str, error: &std::io::Error) -> Closed {
        match error.kind() {
            ErrorKind::TimedOut => Closed::Late,
            _ => Closed::Said(failure(line, way, error)),
        }
    }
}

/// A connection to a proxy that is asked for one to somewhere else.
pub(crate) struct Tunnel {
    pub(crate) line: Shared<Line>,
    put: Option<Put>,
    inbox: Inbox,
    asks: Asks,
}

enum Asks {
    /// In HTTP, which is answered with a head of so many octets at most.
    Http(usize),
    Socks(Socks),
}

impl Tunnel {
    /// Sends a CONNECT with these headers.
    pub(crate) fn http(
        line: Shared<Line>,
        proxy: &Url,
        to: &str,
        headers: &[String],
        most: usize,
    ) -> Result<Tunnel, String> {
        let mut headers = headers.to_vec();
        if let Some(who) = basic(proxy) {
            drop_header(&mut headers, "Proxy-Authorization");
            headers.extend(["Proxy-Authorization".to_owned(), who]);
        }
        let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
        let mut url = Url::default();
        url.opaque = to.to_owned();
        let out = Outgoing {
            method: "CONNECT",
            headers: &headers,
            trailers: &[],
            length: 0,
            encoding: Encoding::None,
            closes: false,
        };
        let head = request_head(&url, to, &out, false, "")?;
        let until = wall_clock().saturating_add(ANSWERS);
        line.until(Way::Read, until);
        line.until(Way::Write, until);
        Ok(Tunnel {
            put: Some(Put::new(&line, head.into_bytes())),
            line,
            inbox: Inbox::default(),
            asks: Asks::Http(most),
        })
    }

    /// Greets a proxy that speaks SOCKS5.
    pub(crate) fn socks(line: Shared<Line>, proxy: &Url, host: &str, port: &str) -> Tunnel {
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let socks = Socks {
            host: host.to_owned(),
            port: port.to_owned(),
            user: proxy.user.clone(),
            step: Step::Greets,
            need: 2,
        };
        Tunnel {
            put: Some(Put::new(&line, socks.greeting())),
            line,
            inbox: Inbox::default(),
            asks: Asks::Socks(socks),
        }
    }

    /// What it waits for when it has not ended.
    pub(crate) fn wait(&self, waker: &Waker) -> Outside {
        match &self.put {
            Some(put) => put.wait(waker),
            None => self.line.wait(Way::Read, waker),
        }
    }

    /// Goes on, and answers how it ended, or `None` when it has not. A proxy
    /// that speaks HTTP answers a response, which may be that it refuses.
    pub(crate) fn go(&mut self) -> Option<Result<Option<Response>, Closed>> {
        loop {
            if let Some(put) = &mut self.put {
                match put.go()? {
                    Ok(()) => self.put = None,
                    Err(error) => return Some(Err(Closed::of(&self.line, "write", &error))),
                }
            }
            let (line, inbox) = (&self.line, &mut self.inbox);
            match &mut self.asks {
                Asks::Http(most) => {
                    let broke = match inbox.fill(line) {
                        Ok(false) => return None,
                        Ok(true) => None,
                        Err(error) => Some(Closed::of(line, "read", &error)),
                    };
                    let within = &inbox.held[..inbox.held.len().min(*most)];
                    // No more than that is looked at.
                    let ended = inbox.ended || within.len() == *most;
                    let opened = match read_response(within, ended, "CONNECT") {
                        Ok(None) => continue,
                        Ok(Some((response, _))) => Ok(Some(response)),
                        Err(bad) => Err(broke.unwrap_or_else(|| Closed::Said(bad.text()))),
                    };
                    line.until(Way::Read, 0);
                    line.until(Way::Write, 0);
                    return Some(opened);
                }
                Asks::Socks(socks) => {
                    let next = match inbox.held.len() < socks.need {
                        true => match socks.read(line, &mut inbox.held) {
                            Ok(true) => continue,
                            Ok(false) => return None,
                            Err(closed) => Err(closed),
                        },
                        false => {
                            let held = std::mem::take(&mut inbox.held);
                            socks.take(&held).map_err(Closed::Said)
                        }
                    };
                    match next {
                        Ok(Next::Sends(octets)) => self.put = Some(Put::new(line, octets)),
                        Ok(Next::Reads) => {}
                        Ok(Next::Over) => return Some(Ok(None)),
                        Err(Closed::Late) => return Some(Err(Closed::Late)),
                        Err(Closed::Said(why)) => {
                            let why = socks.says(line, &why);
                            return Some(Err(Closed::Said(why)));
                        }
                    }
                }
            }
        }
    }
}

/// What a client says to a proxy that speaks SOCKS5, and where it stands.
struct Socks {
    host: String,
    port: String,
    user: Option<(String, Option<String>)>,
    step: Step,
    /// How many octets the proxy answers next.
    need: usize,
}

/// What the proxy says next.
#[derive(Clone, Copy)]
enum Step {
    Greets,
    /// Whether it knows who asks.
    Knows,
    /// Whether it opened the connection.
    Opens,
    /// The length of the name of its own end.
    Names,
    Ends,
}

enum Next {
    Sends(Vec<u8>),
    Reads,
    Over,
}

const SOCKS5: u8 = 5;

impl Socks {
    fn greeting(&self) -> Vec<u8> {
        match self.user {
            None => vec![SOCKS5, 1, 0],
            Some(_) => vec![SOCKS5, 2, 0, 2],
        }
    }

    fn port(&self) -> Result<u16, String> {
        let port = self.port.parse::<u16>().ok().filter(|&port| port > 0);
        port.ok_or_else(|| format!("port number out of range {}", self.port))
    }

    /// Reads what it needs and nothing after, which is not the proxy's own.
    /// Answers whether anything came.
    fn read(&self, line: &Line, held: &mut Vec<u8>) -> Result<bool, Closed> {
        let mut more = [0; 256];
        let left = (self.need - held.len()).min(more.len());
        match line.read(&mut more[..left]) {
            Ok(0) => Err(Closed::Said(match held.is_empty() {
                true => "EOF".to_owned(),
                false => "unexpected EOF".to_owned(),
            })),
            Ok(count) => {
                held.extend_from_slice(&more[..count]);
                Ok(true)
            }
            Err(error) => match error.kind() {
                ErrorKind::WouldBlock => Ok(false),
                ErrorKind::Interrupted => Ok(true),
                _ => Err(Closed::of(line, "read", &error)),
            },
        }
    }

    /// Why it failed, in words.
    fn says(&self, line: &Line, why: &str) -> String {
        let (host, port) = (&self.host, &self.port);
        let ends = match (self.port(), host.contains(':')) {
            (Err(_), _) => String::new(),
            (_, true) => format!(" {}->[{host}]:{port}", line.remote.text()),
            (_, false) => format!(" {}->{host}:{port}", line.remote.text()),
        };
        format!("socks connect tcp{ends}: {why}")
    }

    /// What comes after these octets of the proxy's, of which there are as
    /// many as it needs.
    fn take(&mut self, held: &[u8]) -> Result<Next, String> {
        let versioned = || match held[0] {
            SOCKS5 => Ok(()),
            other => Err(format!("unexpected protocol version {other}")),
        };
        match self.step {
            Step::Greets => {
                versioned()?;
                match (held[1], &self.user) {
                    (0xff, _) => Err("no acceptable authentication methods".to_owned()),
                    (_, None) | (0, _) => self.ask(),
                    (2, Some((name, password))) => {
                        let password = password.as_deref().unwrap_or_default();
                        let lengths = (u8::try_from(name.len()), u8::try_from(password.len()));
                        let (Ok(named @ 1..), Ok(length)) = lengths else {
                            return Err("invalid username/password".to_owned());
                        };
                        let octets =
                            [&[1, named], name.as_bytes(), &[length], password.as_bytes()].concat();
                        (self.step, self.need) = (Step::Knows, 2);
                        Ok(Next::Sends(octets))
                    }
                    (method, _) => Err(format!("unsupported authentication method {method}")),
                }
            }
            Step::Knows => match held {
                [1, 0] => self.ask(),
                [1, _] => Err("username/password authentication failed".to_owned()),
                _ => Err("invalid username/password version".to_owned()),
            },
            Step::Opens => {
                versioned()?;
                let refusal = match held[1] {
                    0 => None,
                    1 => Some("general SOCKS server failure".to_owned()),
                    2 => Some("connection not allowed by ruleset".to_owned()),
                    3 => Some("network unreachable".to_owned()),
                    4 => Some("host unreachable".to_owned()),
                    5 => Some("connection refused".to_owned()),
                    6 => Some("TTL expired".to_owned()),
                    7 => Some("command not supported".to_owned()),
                    8 => Some("address type not supported".to_owned()),
                    code => Some(format!("unknown code: {code}")),
                };
                if let Some(refusal) = refusal {
                    return Err(format!("unknown error {refusal}"));
                }
                if held[2] != 0 {
                    return Err("non-zero reserved field".to_owned());
                }
                (self.step, self.need) = match held[3] {
                    1 => (Step::Ends, 4 + 2),
                    4 => (Step::Ends, 16 + 2),
                    3 => (Step::Names, 1),
                    other => return Err(format!("unknown address type {other}")),
                };
                Ok(Next::Reads)
            }
            Step::Names => {
                (self.step, self.need) = (Step::Ends, usize::from(held[0]) + 2);
                Ok(Next::Reads)
            }
            Step::Ends => Ok(Next::Over),
        }
    }

    /// Asks for the connection.
    fn ask(&mut self) -> Result<Next, String> {
        let port = self.port()?;
        let mut octets = vec![SOCKS5, 1, 0];
        match self.host.parse::<IpAddr>().map(|ip| ip.to_canonical()) {
            Ok(IpAddr::V4(ip)) => {
                octets.push(1);
                octets.extend(ip.octets());
            }
            Ok(IpAddr::V6(ip)) => {
                octets.push(4);
                octets.extend(ip.octets());
            }
            Err(_) => {
                let length = u8::try_from(self.host.len()).map_err(|_| "FQDN too long")?;
                octets.extend([3, length]);
                octets.extend(self.host.bytes());
            }
        }
        octets.extend(port.to_be_bytes());
        (self.step, self.need) = (Step::Opens, 4);
        Ok(Next::Sends(octets))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_kept_from_the_proxy_by_name_address_or_network() {
        let except = "a.com, .b.com,*.c.com:80,10.1.0.0/16,[2001:db8::1]:443";
        let is_excepted = |host, port| is_excepted(except, host, port);
        for (host, port) in [
            ("localhost", "80"),
            ("127.0.0.9", "80"),
            ("a.com", "80"),
            ("x.A.com", "80"),
            ("x.b.com", "80"),
            ("x.c.com", "80"),
            ("10.1.2.3", "80"),
            ("2001:db8::1", "443"),
        ] {
            assert!(is_excepted(host, port), "{host}:{port}");
        }
        for (host, port) in [
            ("xa.com", "80"),
            ("b.com", "80"),
            ("x.c.com", "443"),
            ("10.2.2.3", "80"),
            ("2001:db8::1", "80"),
        ] {
            assert!(!is_excepted(host, port), "{host}:{port}");
        }
    }

    #[test]
    fn a_host_outside_ascii_is_named_as_it_is_asked_for() {
        let is_excepted = |except: &str| super::is_excepted(except, "www.xn--mnchen-3ya.de", "80");
        for except in [
            "m\u{fc}nchen.de",
            ".M\u{dc}NCHEN.de",
            "*.m\u{fc}nchen.de:80",
        ] {
            assert!(is_excepted(except), "{except}");
        }
        assert!(!is_excepted(
            "munchen.de,www.m\u{fc}nchen.de:81,a\u{fffd}.de"
        ));
        let proxy = named("m\u{fc}nchen.de:3128").map(|url| url.format());
        assert_eq!(proxy.as_deref(), Some("http://xn--mnchen-3ya.de:3128"));
    }

    #[test]
    fn a_variable_names_a_proxy_by_url_or_host() {
        let url = |proxy: &str| named(proxy).map(|url| url.format());
        assert_eq!(url("a.com:3128").unwrap(), "http://a.com:3128");
        assert_eq!(url("socks5://a.com").unwrap(), "socks5://a.com");
        assert_eq!(url(""), None);
        let http = Named {
            http: named("a.com"),
            is_cgi: true,
            ..Named::default()
        };
        let to = Url::parse("http://b.com/", false).unwrap();
        let why = http.proxy(&to, "b.com", "80").err().unwrap();
        assert!(why.starts_with("refusing to use HTTP_PROXY"), "{why}");
    }

    /// What a client of SOCKS5 says when the proxy answers these, and how it
    /// ends.
    fn talk(user: Option<(&str, &str)>, host: &str, answers: &[&[u8]]) -> (Vec<u8>, String) {
        let user = user.map(|(name, password)| (name.into(), Some(password.into())));
        let mut socks = Socks {
            host: host.to_owned(),
            port: "80".to_owned(),
            user,
            step: Step::Greets,
            need: 2,
        };
        let mut said = socks.greeting();
        for answer in answers {
            assert_eq!(answer.len(), socks.need);
            match socks.take(answer) {
                Ok(Next::Sends(octets)) => said.extend(octets),
                Ok(Next::Reads) => {}
                Ok(Next::Over) => return (said, "over".to_owned()),
                Err(why) => return (said, why),
            }
        }
        (said, "goes on".to_owned())
    }

    #[test]
    fn a_proxy_of_socks5_is_asked_by_name_or_address() {
        let (said, end) = talk(
            Some(("ann", "pw")),
            "a.b",
            &[&[5, 2], &[1, 0], &[5, 0, 0, 3], &[1], &[b'x', 0, 1]],
        );
        let want = b"\x05\x02\x00\x02\x01\x03ann\x02pw\x05\x01\x00\x03\x03a.b\x00\x50";
        assert_eq!((&said[..], &*end), (&want[..], "over"));
        let (said, end) = talk(None, "10.0.0.1", &[&[5, 0], &[5, 5, 0, 1]]);
        let want = b"\x05\x01\x00\x05\x01\x00\x01\x0a\x00\x00\x01\x00\x50";
        assert_eq!(said, want);
        assert_eq!(end, "unknown error connection refused");
        let (_, end) = talk(Some(("ann", "pw")), "a.b", &[&[5, 2], &[1, 1]]);
        assert_eq!(end, "username/password authentication failed");
        let (_, end) = talk(None, "a.b", &[&[4, 0]]);
        assert_eq!(end, "unexpected protocol version 4");
    }
}
