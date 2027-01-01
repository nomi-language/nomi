//! What a request for the content of a file is answered with: the whole of it,
//! the ranges it asks for, or that the client has it already.

use nomi_num::Int;
use nomi_rt::Bytes;

use crate::encoding::hex_encode;
use crate::http::{format_time, headers, parse_time, trim, Headers};
use crate::router::{bad_target, Answered, Flat};
use crate::sniff;
use crate::url::Url;

const SECOND: i64 = 1_000_000_000;

/// The type a file's extension says it is of, by extension.
const TYPES: [(&str, &str); 65] = [
    (".ai", "application/postscript"),
    (".apk", "application/vnd.android.package-archive"),
    (".apng", "image/apng"),
    (".avif", "image/avif"),
    (".bin", "application/octet-stream"),
    (".bmp", "image/bmp"),
    (".com", "application/octet-stream"),
    (".css", "text/css; charset=utf-8"),
    (".csv", "text/csv; charset=utf-8"),
    (".doc", "application/msword"),
    (
        ".docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    (".ehtml", "text/html; charset=utf-8"),
    (".eml", "message/rfc822"),
    (".eps", "application/postscript"),
    (".exe", "application/octet-stream"),
    (".flac", "audio/flac"),
    (".gif", "image/gif"),
    (".gz", "application/gzip"),
    (".htm", "text/html; charset=utf-8"),
    (".html", "text/html; charset=utf-8"),
    (".ico", "image/vnd.microsoft.icon"),
    (".ics", "text/calendar; charset=utf-8"),
    (".jfif", "image/jpeg"),
    (".jpeg", "image/jpeg"),
    (".jpg", "image/jpeg"),
    (".js", "text/javascript; charset=utf-8"),
    (".json", "application/json"),
    (".m4a", "audio/mp4"),
    (".mjs", "text/javascript; charset=utf-8"),
    (".mp3", "audio/mpeg"),
    (".mp4", "video/mp4"),
    (".oga", "audio/ogg"),
    (".ogg", "audio/ogg"),
    (".ogv", "video/ogg"),
    (".opus", "audio/ogg"),
    (".pdf", "application/pdf"),
    (".pjp", "image/jpeg"),
    (".pjpeg", "image/jpeg"),
    (".png", "image/png"),
    (".ppt", "application/vnd.ms-powerpoint"),
    (
        ".pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    (".ps", "application/postscript"),
    (".rdf", "application/rdf+xml"),
    (".rtf", "application/rtf"),
    (".shtml", "text/html; charset=utf-8"),
    (".svg", "image/svg+xml"),
    (".text", "text/plain; charset=utf-8"),
    (".tif", "image/tiff"),
    (".tiff", "image/tiff"),
    (".txt", "text/plain; charset=utf-8"),
    (".vtt", "text/vtt; charset=utf-8"),
    (".wasm", "application/wasm"),
    (".wav", "audio/wav"),
    (".weba", "audio/webm"),
    (".webm", "video/webm"),
    (".webp", "image/webp"),
    (".xbl", "text/xml; charset=utf-8"),
    (".xbm", "image/x-xbitmap"),
    (".xht", "application/xhtml+xml"),
    (".xhtml", "application/xhtml+xml"),
    (".xls", "application/vnd.ms-excel"),
    (
        ".xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    (".xml", "text/xml; charset=utf-8"),
    (".xsl", "text/xml; charset=utf-8"),
    (".zip", "application/zip"),
];

/// What a file with this name and these octets is, as a header says it.
pub fn content_type(name: &str, data: &[u8]) -> &'static str {
    let file = name.rsplit('/').next().unwrap_or_default();
    let extension = file.rfind('.').map_or("", |at| &file[at..]).to_lowercase();
    match TYPES.binary_search_by(|(of, _)| (*of).cmp(&extension)) {
        Ok(at) => TYPES[at].1,
        Err(_) => sniff::content_type(data),
    }
}

/// Whether a condition a request makes holds, or `None` when it makes none.
type Holds = Option<bool>;

struct Asked<'a> {
    method: &'a str,
    headers: Headers<'a>,
    /// When the file was last modified, in nanoseconds from the start of 1970,
    /// when that is known.
    modified: Option<i64>,
}

impl Asked<'_> {
    /// The first value of a header, or "".
    fn get(&self, name: &str) -> &str {
        let values = self.headers.get(name).and_then(|values| values.first());
        values.copied().unwrap_or_default()
    }

    fn reads(&self) -> bool {
        matches!(self.method, "GET" | "HEAD")
    }

    /// Whether one of the tags in a header is that of the file, or a star.
    fn has_tag(&self, name: &str, same: impl Fn(&str) -> bool) -> Holds {
        let mut rest = self.get(name);
        if rest.is_empty() {
            return None;
        }
        loop {
            rest = trim(rest);
            if let Some(after) = rest.strip_prefix(',') {
                rest = after;
                continue;
            }
            if rest.starts_with('*') {
                return Some(true);
            }
            let Some((tag, after)) = scan_tag(rest) else {
                return Some(false);
            };
            if same(tag) {
                return Some(true);
            }
            rest = after;
        }
    }

    /// Whether the file is no newer than a header says.
    fn is_no_newer(&self, name: &str) -> Holds {
        // The start of 1970 stands for no time here.
        let modified = self.modified.filter(|&at| at != 0)?;
        Some(modified / SECOND <= seconds(self.get(name))?)
    }

    /// Whether the ranges a request asks for are of the file as it is.
    fn has_that_range(&self, tag: &str) -> bool {
        let range = self.get("If-Range");
        if !self.reads() || range.is_empty() {
            return true;
        }
        match scan_tag(range) {
            Some((asked, _)) => is_strong(asked, tag),
            None => {
                let modified = self.modified.map(|at| at / SECOND);
                modified.is_some() && modified == seconds(range)
            }
        }
    }
}

/// A date in a header.
fn seconds(date: &str) -> Option<i64> {
    let nanos = parse_time(date).0.ok()?;
    // A date is of whole seconds, from the year 0 to 9999.
    nanos.quo_rem(&Int::from(SECOND)).ok()?.0.as_i64()
}

/// The tag at the start of a text, and what follows it.
fn scan_tag(text: &str) -> Option<(&str, &str)> {
    let text = trim(text);
    let quoted = text.strip_prefix("W/").unwrap_or(text);
    let inner = quoted.strip_prefix('"')?;
    let end = inner.find('"')?;
    let plain = |b: u8| b > b' ' && b != 0x7f;
    if !inner[..end].bytes().all(plain) {
        return None;
    }
    Some(text.split_at(text.len() - inner.len() + end + 1))
}

fn is_strong(asked: &str, tag: &str) -> bool {
    asked == tag && asked.starts_with('"')
}

fn is_weak(asked: &str, tag: &str) -> bool {
    let bare = |tag: &str| tag.strip_prefix("W/").unwrap_or(tag).to_owned();
    bare(asked) == bare(tag)
}

/// Where a range starts and how long it is.
type Range = (usize, usize);

/// The ranges of `size` octets that a header asks for.
fn read_ranges(header: &str, size: usize) -> Result<Vec<Range>, &'static str> {
    const INVALID: &str = "invalid range";
    if header.is_empty() {
        return Ok(Vec::new());
    }
    // A number past what a file can be long is still one.
    let number = |text: &str| -> Result<usize, &str> {
        let number: i64 = text.parse().map_err(|_| INVALID)?;
        usize::try_from(number).map_err(|_| INVALID)
    };
    let (mut ranges, mut past) = (Vec::new(), false);
    for range in header.strip_prefix("bytes=").ok_or(INVALID)?.split(',') {
        let range = trim(range);
        if range.is_empty() {
            continue;
        }
        let (start, end) = range.split_once('-').ok_or(INVALID)?;
        let (start, end) = (trim(start), trim(end));
        if start.is_empty() {
            if end.starts_with('-') {
                return Err(INVALID);
            }
            let length = number(end)?.min(size);
            ranges.push((size - length, length));
            continue;
        }
        let start = number(start)?;
        if start >= size {
            past = true;
            continue;
        }
        let end = match end {
            "" => size - 1,
            end => number(end)?,
        };
        if start > end {
            return Err(INVALID);
        }
        ranges.push((start, end.min(size - 1) - start + 1));
    }
    if past && ranges.is_empty() && size > 0 {
        return Err("invalid range: failed to overlap");
    }
    Ok(ranges)
}

/// The octets of several ranges, each with a head of its own, and the line
/// between them. That is made from what is asked, so the same request has the
/// same answer.
fn parts(data: &[u8], ranges: &[Range], kind: &str) -> (String, Vec<u8>) {
    let boundary =
        hex_encode(&nomi_crypto::sha256(format!("{ranges:?}").as_bytes()))[..60].to_owned();
    let mut out = Vec::new();
    for (n, &range) in ranges.iter().enumerate() {
        let before = if n == 0 { "" } else { "\r\n" };
        let place = place(range, data.len());
        let head = format!(
            "{before}--{boundary}\r\nContent-Range: {place}\r\nContent-Type: {kind}\r\n\r\n"
        );
        out.extend(head.bytes());
        out.extend(&data[range.0..range.0 + range.1]);
    }
    out.extend(format!("\r\n--{boundary}--\r\n").bytes());
    (boundary, out)
}

fn place((start, length): Range, size: usize) -> String {
    // The end of a range of nothing is before its start.
    let end = (start + length) as i64 - 1;
    format!("bytes {start}-{end}/{size}")
}

/// `std::http::host.answer_content`: what is answered for a request of `data`,
/// a file with this name that was modified then, or at an unknown time when
/// that is negative. `set` is headers the answer has already.
pub(crate) fn answer(
    method: &str,
    target: &str,
    asked: Vec<&str>,
    name: &str,
    modified: &Int,
    set: Vec<&str>,
    data: &Bytes,
) -> Flat {
    if Url::parse(target.as_bytes(), false).is_err() {
        return bad_target();
    }
    let modified = modified.saturated();
    let asked = Asked {
        method,
        headers: headers(&asked),
        modified: (modified >= 0).then_some(modified),
    };
    let mut answer = Answered::new(200);
    for (name, values) in headers(&set) {
        let values = values.into_iter().map(str::to_owned).collect();
        answer.headers.insert(name, values);
    }
    if !answer.headers.contains_key("Content-Type") {
        answer.set("Content-Type", content_type(name, data));
    }
    if modified > 0 {
        answer.set("Last-Modified", format_time(&modified.into()));
    }

    let tag = answer.get("Etag").to_owned();
    let matches = asked.has_tag("If-Match", |other| is_strong(other, &tag));
    let kept = matches.or_else(|| asked.is_no_newer("If-Unmodified-Since"));
    let known = asked.has_tag("If-None-Match", |other| is_weak(other, &tag));
    let same = known.or_else(|| {
        asked
            .is_no_newer("If-Modified-Since")
            .filter(|_| asked.reads())
    });
    if kept == Some(false) || same == Some(true) && !asked.reads() {
        answer.status = 412;
        return answer.flat();
    }
    if same == Some(true) {
        answer.status = 304;
        for name in ["Content-Type", "Content-Length", "Content-Encoding"] {
            answer.headers.remove(name);
        }
        if !tag.is_empty() {
            answer.headers.remove("Last-Modified");
        }
        return answer.flat();
    }

    let range = asked.has_that_range(&tag).then_some(asked.get("Range"));
    let ranges = match read_ranges(range.unwrap_or_default(), data.len()) {
        Ok(ranges) => ranges,
        Err(why) => {
            if why.ends_with("overlap") {
                answer.set("Content-Range", format!("bytes */{}", data.len()));
            }
            for name in ["Cache-Control", "Content-Encoding", "Etag", "Last-Modified"] {
                answer.headers.remove(name);
            }
            return answer.error(416, why).flat();
        }
    };
    // More than the whole is asked for by mistake, or to do harm.
    let whole = ranges.iter().map(|(_, length)| length).sum::<usize>() > data.len();
    let ranges = if whole { Vec::new() } else { ranges };
    let mut length = data.len();
    match &ranges[..] {
        [] => answer.body = data.clone(),
        &[range] => {
            answer.set("Content-Range", place(range, data.len()));
            answer.body = Bytes::from(&data[range.0..range.0 + range.1]);
        }
        ranges => {
            let (boundary, body) = parts(data, ranges, answer.get("Content-Type"));
            let kind = format!("multipart/byteranges; boundary={boundary}");
            answer.set("Content-Type", kind);
            answer.body = Bytes::from(&body[..]);
        }
    }
    if !ranges.is_empty() {
        answer.status = 206;
        length = answer.body.len();
    }
    answer.set("Accept-Ranges", "bytes");
    if !ranges.is_empty() || answer.get("Content-Encoding").is_empty() {
        answer.set("Content-Length", length.to_string());
    }
    if method == "HEAD" {
        answer.body = Bytes::from(&[][..]);
    }
    answer.flat()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The committed cases leave these out, since the boundary is made up.
    #[test]
    fn several_ranges_are_parts_of_one_body() {
        let asked = vec!["Range", "bytes=0-0, 3-"];
        let (answer, got) = answer(
            "GET",
            "/",
            asked,
            "a.txt",
            &Int::from(-1i64),
            Vec::new(),
            &Bytes::from(&b"hello\xff"[..]),
        );
        let kind = answer[answer.len() - 1].clone();
        let boundary = kind
            .strip_prefix("multipart/byteranges; boundary=")
            .unwrap();
        assert_eq!(boundary.len(), 60);
        let part = |range, data: &[u8]| {
            let kind = "text/plain; charset=utf-8";
            let head = format!(
                "--{boundary}\r\nContent-Range: bytes {range}/6\r\nContent-Type: {kind}\r\n\r\n"
            );
            [head.as_bytes(), data, b"\r\n"].concat()
        };
        let end = format!("--{boundary}--\r\n").into_bytes();
        let body = [part("0-0", b"h"), part("3-5", b"lo\xff"), end].concat();
        assert_eq!(answer[1], "206");
        assert_eq!(got[..], body[..]);
        assert_eq!(answer[5], body.len().to_string());
    }
}
