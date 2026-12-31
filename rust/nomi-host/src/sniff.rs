//! What a body holds, by how it begins, as Go's `http.DetectContentType`
//! tells (the MIME Sniffing Standard).

const HTML: [&str; 17] = [
    "<!DOCTYPE HTML",
    "<HTML",
    "<HEAD",
    "<SCRIPT",
    "<IFRAME",
    "<H1",
    "<DIV",
    "<FONT",
    "<TABLE",
    "<A",
    "<STYLE",
    "<TITLE",
    "<B",
    "<BODY",
    "<BR",
    "<P",
    "<!--",
];

/// How data of a kind begins: these octets, so many of any value, and these.
struct Start(&'static [u8], usize, &'static [u8], &'static str);

/// In the order they are tried.
const BEFORE_MP4: [Start; 19] = [
    Start(b"%PDF-", 0, b"", "application/pdf"),
    Start(b"%!PS-Adobe-", 0, b"", "application/postscript"),
    Start(b"\xFE\xFF", 2, b"", "text/plain; charset=utf-16be"),
    Start(b"\xFF\xFE", 2, b"", "text/plain; charset=utf-16le"),
    Start(b"\xEF\xBB\xBF", 1, b"", "text/plain; charset=utf-8"),
    Start(b"\0\0\x01\0", 0, b"", "image/x-icon"),
    Start(b"\0\0\x02\0", 0, b"", "image/x-icon"),
    Start(b"BM", 0, b"", "image/bmp"),
    Start(b"GIF87a", 0, b"", "image/gif"),
    Start(b"GIF89a", 0, b"", "image/gif"),
    Start(b"RIFF", 4, b"WEBPVP", "image/webp"),
    Start(b"\x89PNG\r\n\x1A\n", 0, b"", "image/png"),
    Start(b"\xFF\xD8\xFF", 0, b"", "image/jpeg"),
    Start(b"FORM", 4, b"AIFF", "audio/aiff"),
    Start(b"ID3", 0, b"", "audio/mpeg"),
    Start(b"OggS\0", 0, b"", "application/ogg"),
    Start(b"MThd\0\0\0\x06", 0, b"", "audio/midi"),
    Start(b"RIFF", 4, b"AVI ", "video/avi"),
    Start(b"RIFF", 4, b"WAVE", "audio/wave"),
];

const AFTER_MP4: [Start; 12] = [
    Start(b"\x1A\x45\xDF\xA3", 0, b"", "video/webm"),
    Start(b"", 34, b"LP", "application/vnd.ms-fontobject"),
    Start(b"\0\x01\0\0", 0, b"", "font/ttf"),
    Start(b"OTTO", 0, b"", "font/otf"),
    Start(b"ttcf", 0, b"", "font/collection"),
    Start(b"wOFF", 0, b"", "font/woff"),
    Start(b"wOF2", 0, b"", "font/woff2"),
    Start(b"\x1F\x8B\x08", 0, b"", "application/x-gzip"),
    Start(b"PK\x03\x04", 0, b"", "application/zip"),
    Start(b"Rar!\x1A\x07\0", 0, b"", "application/x-rar-compressed"),
    Start(
        b"Rar!\x1A\x07\x01\0",
        0,
        b"",
        "application/x-rar-compressed",
    ),
    Start(b"\0asm", 0, b"", "application/wasm"),
];

/// The MIME type of a body, which its first 512 octets tell.
pub(crate) fn content_type(data: &[u8]) -> &'static str {
    let data = &data[..data.len().min(512)];
    let space = |b: &u8| matches!(b, b'\t' | b'\n' | 0x0c | b'\r' | b' ');
    let blank = data.iter().take_while(|b| space(b)).count();
    let text = &data[blank..];
    if HTML.iter().any(|tag| is_tag(text, tag)) {
        return "text/html; charset=utf-8";
    }
    if text.starts_with(b"<?xml") {
        return "text/xml; charset=utf-8";
    }
    let among = |starts: &[Start]| starts.iter().find(|s| s.begins(data)).map(|s| s.3);
    let binary = |b: &u8| matches!(b, 0..=0x08 | 0x0b | 0x0e..=0x1a | 0x1c..=0x1f);
    among(&BEFORE_MP4)
        .or_else(|| is_mp4(data).then_some("video/mp4"))
        .or_else(|| among(&AFTER_MP4))
        .unwrap_or_else(|| match text.iter().any(binary) {
            true => "application/octet-stream",
            false => "text/plain; charset=utf-8",
        })
}

impl Start {
    fn begins(&self, data: &[u8]) -> bool {
        let rest = data.strip_prefix(self.0);
        let rest = rest.and_then(|rest| rest.get(self.1..));
        rest.is_some_and(|rest| rest.starts_with(self.2))
    }
}

/// Whether `text` begins with a tag in either case, and something ends its
/// name.
fn is_tag(text: &[u8], tag: &str) -> bool {
    let Some((start, rest)) = text.split_at_checked(tag.len()) else {
        return false;
    };
    let ended = matches!(rest.first(), Some(b' ' | b'>'));
    ended && start.eq_ignore_ascii_case(tag.as_bytes())
}

/// Whether a box named `ftyp` has a brand that begins `mp4`.
fn is_mp4(data: &[u8]) -> bool {
    let Some((size, rest)) = data.split_first_chunk() else {
        return false;
    };
    let size = u32::from_be_bytes(*size) as usize;
    if data.len() < 12 || data.len() < size || !size.is_multiple_of(4) || !rest.starts_with(b"ftyp")
    {
        return false;
    }
    let brands = data[..size].as_chunks::<4>().0.iter().enumerate();
    // The fourth word is a version.
    let mut brands = brands.filter(|&(at, _)| at >= 2 && at != 3);
    brands.any(|(_, brand)| brand.starts_with(b"mp4"))
}
