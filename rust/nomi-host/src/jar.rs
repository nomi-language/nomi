//! `http/host`'s `Jar`: the cookies a client was given, and which of them a
//! request takes along, as Go's `net/http/cookiejar` has them without a list
//! of public suffixes (internal/stdhttp/cookies.go).

use std::net::IpAddr;
use std::sync::Mutex;

use nomi_num::Int;
use nomi_rt::{Halt, Opaque, Shared, Value};

use crate::connection::{answer, wall_clock};
use crate::cookie::Cookie;
use crate::http::split_address;
use crate::streams::locked;
use crate::url::Url;
use crate::{argument, Acting};

/// A cookie that a jar keeps.
struct Entry {
    /// The last two parts of the name of the host it came from. A host whose
    /// name ends in others is sent none of it.
    key: String,
    domain: String,
    /// Whether it is for that host alone.
    host_only: bool,
    path: String,
    name: String,
    value: String,
    quoted: bool,
    secure: bool,
    /// When it is over, in nanoseconds since 1970, if it ever is.
    until: Option<Int>,
}

/// The jar's cookies, oldest first.
#[derive(Default)]
pub(crate) struct Jar(Mutex<Vec<Entry>>);

impl Opaque for Jar {
    fn type_name(&self) -> &str {
        "http/host.Jar"
    }
}

/// Where a request goes, as a jar sees it.
struct Site {
    host: String,
    key: String,
    is_https: bool,
}

impl Site {
    /// `None` for an address that has no cookies.
    fn of(url: &Url) -> Result<Option<Site>, Halt> {
        if !matches!(&url.scheme[..], b"http" | b"https") {
            return Ok(None);
        }
        let host = match std::str::from_utf8(&url.host) {
            Ok(host) if host.is_ascii() => host,
            _ => return Err(Halt::unsupported("the cookies of a host outside ASCII")),
        };
        let has_port = match host.matches(':').count() {
            0 => false,
            1 => true,
            _ => host.starts_with('[') && host.contains("]:"),
        };
        let host = match has_port.then(|| split_address(host)) {
            None => host,
            Some(Ok((host, _))) => host,
            Some(Err(_)) => return Ok(None),
        };
        let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
        Ok(Some(Site {
            key: key(&host).to_owned(),
            is_https: url.scheme == b"https",
            host,
        }))
    }
}

fn is_ip(host: &str) -> bool {
    host.contains([':', '%']) || host.parse::<IpAddr>().is_ok()
}

/// The last two parts of a host's name, or all of one that has no more.
fn key(host: &str) -> &str {
    let last = host.rfind('.').filter(|&at| at > 0 && !is_ip(host));
    let before = last.and_then(|last| host[..last].rfind('.'));
    before.map_or(host, |before| &host[before + 1..])
}

fn is_under(host: &str, domain: &str) -> bool {
    let rest = host.strip_suffix(domain);
    rest.is_some_and(|rest| rest.ends_with('.'))
}

/// The directory of a path, which a cookie that names none is for.
fn directory(path: &str) -> &str {
    match path.rfind('/') {
        Some(last) if last > 0 && path.starts_with('/') => &path[..last],
        _ => "/",
    }
}

/// The domain of a cookie that `host` gave, and whether it is for that host
/// alone, or `None` for one it may not give.
fn domain_of(host: &str, domain: &str) -> Option<(String, bool)> {
    if domain.is_empty() {
        return Some((host.to_owned(), true));
    }
    if is_ip(host) {
        return (host == domain).then(|| (host.to_owned(), true));
    }
    let domain = domain.strip_prefix('.').unwrap_or(domain);
    let is_wrong = domain.is_empty() || domain.starts_with('.') || domain.ends_with('.');
    if is_wrong || !domain.is_ascii() {
        return None;
    }
    let domain = domain.to_ascii_lowercase();
    (host == domain || is_under(host, &domain)).then_some((domain, false))
}

impl Entry {
    fn is_for(&self, site: &Site, path: &str) -> bool {
        let to = self.domain == site.host || !self.host_only && is_under(&site.host, &self.domain);
        let rest = path.strip_prefix(&*self.path);
        let within = rest.is_some_and(|rest| {
            rest.is_empty() || rest.starts_with('/') || self.path.ends_with('/')
        });
        // This machine is as good as one that TLS reaches.
        let is_here = || {
            let last = self.domain.rsplit('.').next();
            let ip = self.domain.parse::<IpAddr>();
            last == Some("localhost") || ip.is_ok_and(|ip| ip.to_canonical().is_loopback())
        };
        self.key == site.key && to && within && (!self.secure || site.is_https || is_here())
    }
}

impl Jar {
    /// What a request to `url` takes along, the cookies of the longest path
    /// first.
    pub(crate) fn cookies<T>(
        &self,
        url: &Url,
        each: impl Fn(&Cookie<'_>) -> T,
    ) -> Result<Vec<T>, Halt> {
        let Some(site) = Site::of(url)? else {
            return Ok(Vec::new());
        };
        let path = match std::str::from_utf8(&url.path) {
            Ok("") => "/",
            Ok(path) => path,
            Err(_) => return Err(Halt::unsupported("the cookies of a path that is no text")),
        };
        let now = Int::from(wall_clock());
        let mut entries = locked(&self.0);
        entries.retain(|entry| entry.until.as_ref().is_none_or(|until| *until > now));
        let mut chosen: Vec<&Entry> = entries
            .iter()
            .filter(|entry| entry.is_for(&site, path))
            .collect();
        chosen.sort_by_key(|entry| std::cmp::Reverse(entry.path.len()));
        let cookie = |entry: &&Entry| {
            each(&Cookie {
                name: &entry.name,
                value: &entry.value,
                quoted: entry.quoted,
                ..Cookie::default()
            })
        };
        Ok(chosen.iter().map(cookie).collect())
    }

    /// Keeps the cookies that came from `url`, and drops those they say are
    /// over.
    pub(crate) fn set(&self, url: &Url, cookies: &[Cookie<'_>]) -> Result<(), Halt> {
        if cookies.is_empty() {
            return Ok(());
        }
        let Some(site) = Site::of(url)? else {
            return Ok(());
        };
        let own = String::from_utf8_lossy(&url.path);
        let now = Int::from(wall_clock());
        let mut entries = locked(&self.0);
        for cookie in cookies {
            let Some((domain, host_only)) = domain_of(&site.host, cookie.domain) else {
                continue;
            };
            let path = match cookie.path.starts_with('/') {
                true => cookie.path,
                false => directory(&own),
            };
            let until = match (cookie.max_age, &cookie.expires) {
                (0, at) => at.as_ref().map(|at| at.nanos()),
                // Go's nanoseconds wrap around past 292 years.
                (age, _) => Some(&now + &age.wrapping_mul(1_000_000_000).into()),
            };
            let is_over = cookie.max_age < 0
                || cookie.max_age == 0 && until.as_ref().is_some_and(|at| *at <= now);
            let entry = Entry {
                key: site.key.clone(),
                domain,
                host_only,
                path: path.to_owned(),
                name: cookie.name.to_owned(),
                value: cookie.value.to_owned(),
                quoted: cookie.quoted,
                secure: cookie.secure,
                until,
            };
            let same = entries.iter().position(|old| {
                (&old.key, &old.domain, &old.path, &old.name)
                    == (&entry.key, &entry.domain, &entry.path, &entry.name)
            });
            match (same, is_over) {
                (Some(at), true) => drop(entries.remove(at)),
                (Some(at), false) => entries[at] = entry,
                (None, true) => {}
                (None, false) => entries.push(entry),
            }
        }
        Ok(())
    }
}

/// The jar and the address of a call, or `None` for an address that is none.
fn asked(a: &[Value]) -> Result<Option<(Shared<Jar>, Url)>, Halt> {
    let (jar, target): (_, &str) = (argument(a, 0)?, argument(a, 1)?);
    let url = Url::parse(target.as_bytes(), false);
    Ok(url.ok().map(|url| (jar, url)))
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.new_jar" => |_, _| answer(Shared::new(Jar::default())),
        "http/host.jar_cookies" => |_, a| {
            let cookies = match asked(a)? {
                Some((jar, url)) => jar.cookies(&url, |cookie| cookie.parts())?,
                None => Vec::new(),
            };
            answer(cookies)
        },
        "http/host.jar_set" => |_, a| {
            let cookies: Vec<Vec<&str>> = argument(a, 2)?;
            let cookies: Vec<_> = cookies.iter().map(|parts| Cookie::of(parts)).collect();
            if let Some((jar, url)) = asked(a)? {
                jar.set(&url, &cookies)?;
            }
            answer(())
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names a request to `to` takes along, of the cookies `from` gave.
    fn sent(cookies: &[(&str, &str)], to: &str) -> String {
        let url = |text: &str| Url::parse(text.as_bytes(), false).ok().unwrap();
        let jar = Jar::default();
        for (from, cookie) in cookies {
            let given = crate::cookie::given([*cookie].into_iter());
            assert!(jar.set(&url(from), &given).is_ok());
        }
        let names = jar.cookies(&url(to), |cookie| cookie.name.to_owned());
        names.ok().unwrap().join(" ")
    }

    #[test]
    fn a_cookie_goes_where_it_is_for() {
        for (from, cookie, to, is_sent) in [
            ("http://a.b.com/x/y", "k=1", "http://a.b.com/x", true),
            ("http://a.b.com/x/y", "k=1", "http://a.b.com/xy", false),
            ("http://a.b.com/", "k=1", "http://b.com/", false),
            (
                "http://a.b.com/",
                "k=1; Domain=.B.com",
                "http://c.b.com/",
                true,
            ),
            (
                "http://a.b.com/",
                "k=1; Domain=c.com",
                "http://c.com/",
                false,
            ),
            ("http://b.com/", "k=1; Domain=com", "http://c.com/", false),
            ("http://b.com/", "k=1; Secure", "http://b.com/", false),
            ("http://b.com/", "k=1; Secure", "https://b.com:1/", true),
            ("http://[::1]:8/", "k=1; Secure", "http://[::1]/", false),
            (
                "http://127.0.0.1/",
                "k=1; Secure",
                "http://127.0.0.1:9/",
                true,
            ),
            ("http://b.com/", "k=1; Max-Age=0", "http://b.com/", false),
            ("http://b.com/", "k=1; Max-Age=9", "http://b.com/", true),
        ] {
            let want = if is_sent { "k" } else { "" };
            assert_eq!(sent(&[(from, cookie)], to), want, "{from} {cookie} {to}");
        }
    }

    #[test]
    fn the_longest_path_is_first_and_a_cookie_replaces_its_own() {
        let from = "http://b.com/";
        let cookies = [
            (from, "a=1"),
            (from, "b=1; Path=/x"),
            (from, "c=1"),
            (from, "a=2"),
            (from, "c=; Max-Age=0"),
        ];
        assert_eq!(sent(&cookies, "http://b.com/x/y"), "b a");
    }
}
