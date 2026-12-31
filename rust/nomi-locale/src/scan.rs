//! The parser of tags (x/text's internal/language, parse.go).
//!
//! It rewrites the text it reads: a subtag is replaced, removed or put in order
//! in place, and later steps read what earlier ones left. The port keeps each
//! step and each position. Where x/text recovers from a panic on an index past
//! the text and calls the tag malformed, a step here answers
//! [`TagError::Syntax`].

use std::ops::Range;

use crate::tables::VARIANT;
use crate::tag::{lang_id, lang_text, region_id, region_text, script_id, Tag};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TagError {
    /// The tag is not well-formed.
    Syntax,
    /// A `-u-` extension gives one key two values.
    DuplicateKey,
    /// The subtag is not a known one.
    Unknown(String),
}

impl TagError {
    pub fn unknown(subtag: &[u8]) -> TagError {
        TagError::Unknown(subtag.iter().copied().map(char::from).collect())
    }
}

type Step<T> = Result<T, TagError>;

pub(crate) struct Scanner {
    /// The text is the first `len` bytes. What a shorter text leaves after
    /// them stays, since a range taken earlier may still name it.
    buf: Vec<u8>,
    len: usize,
    /// The subtag last scanned, empty at the end.
    token: Range<usize>,
    /// Where that subtag starts and ends, and where the next one starts.
    start: usize,
    end: usize,
    next: usize,
    /// The error to answer: the first, unless a later one is
    /// [`TagError::Syntax`].
    error: Option<TagError>,
}

/// Reads a tag that is no grandfathered one, with its subtags as they are.
pub(crate) fn parse(mut scan: Scanner) -> Step<Tag> {
    let mut tag = Tag::default();
    match scan.token.len() {
        0 | 1 => {
            scan.lower(0, scan.len)?;
            if scan.token() != b"x" {
                return Err(TagError::Syntax);
            }
            scan.extensions()?;
        }
        2 | 3 => {
            let end;
            (tag, end) = scan.tag(true)?;
            if scan.token.len() == 1 {
                tag.extensions_at = end;
                scan.extensions()?;
            } else if end < scan.len {
                scan.fail(TagError::Syntax);
            }
        }
        _ => return Err(TagError::Syntax),
    }
    if let Some(error) = scan.error {
        return Err(error);
    }
    if tag.variants_at < scan.len {
        scan.buf.truncate(scan.len);
        tag.text = String::from_utf8(scan.buf).map_err(|_| TagError::Syntax)?;
    } else {
        (tag.variants_at, tag.extensions_at) = (0, 0);
    }
    Ok(tag)
}

/// Whether a byte of a subtag is a letter. The last subtag scanned may have
/// moved, and then the byte is any of the text, of which `-` is no letter.
pub(crate) fn is_letter(b: u8) -> bool {
    b > b'9'
}

impl Scanner {
    pub fn new(s: &str) -> Step<Scanner> {
        let mut scan = Scanner {
            buf: s.replace('_', "-").into_bytes(),
            len: s.len(),
            token: 0..0,
            start: 0,
            end: 0,
            next: 0,
            error: None,
        };
        scan.scan()?;
        Ok(scan)
    }

    fn token(&self) -> &[u8] {
        &self.buf[self.token.clone()]
    }

    fn fail(&mut self, error: TagError) {
        if self.error.is_none() || error == TagError::Syntax {
            self.error = Some(error);
        }
    }

    /// The number found, or 0 after noting the error.
    fn known(&mut self, found: Step<u16>) -> u16 {
        found.unwrap_or_else(|error| {
            self.fail(error);
            0
        })
    }

    fn range(&self, from: usize, to: usize) -> Step<Range<usize>> {
        if from <= to && to <= self.buf.len() {
            Ok(from..to)
        } else {
            Err(TagError::Syntax)
        }
    }

    fn lower(&mut self, from: usize, to: usize) -> Step<()> {
        if from < to {
            let range = self.range(from, to.min(self.len))?;
            self.buf[range].make_ascii_lowercase();
        }
        Ok(())
    }

    /// Writes `s` at `at`, as far as the text goes.
    fn write(&mut self, at: usize, s: &[u8]) -> Step<()> {
        let range = self.range(at, self.len)?;
        for (to, from) in self.buf[range].iter_mut().zip(s) {
            *to = *from;
        }
        Ok(())
    }

    /// Joins ranges of the text with `-`.
    fn join(&self, parts: &[Range<usize>]) -> Vec<u8> {
        let parts: Vec<&[u8]> = parts.iter().map(|r| &self.buf[r.clone()]).collect();
        parts.join(&b'-')
    }

    /// Makes room for `size` bytes in place of those from `start` to `end`.
    fn resize(&mut self, start: usize, end: usize, size: usize) -> Step<()> {
        self.start = start;
        let new_end = start + size;
        if new_end == end {
            return Ok(());
        }
        let tail = self.range(end, self.len)?;
        let len = new_end + tail.len();
        if len > self.buf.len() {
            self.buf.resize(len, 0);
        }
        self.buf.copy_within(tail, new_end);
        self.len = len;
        self.next = (new_end + self.next)
            .checked_sub(self.end)
            .ok_or(TagError::Syntax)?;
        self.end = new_end;
        Ok(())
    }

    /// Writes `with` in place of the subtag last scanned.
    fn replace(&mut self, with: &str) -> Step<()> {
        self.resize(self.start, self.end, with.len())?;
        self.write(self.start, with.as_bytes())
    }

    /// Removes the subtag last scanned. A call to [`Scanner::scan`] follows.
    fn remove_token(&mut self) -> Step<()> {
        let (to, from) = match self.start.checked_sub(1) {
            None => (0, self.next),
            Some(dash) => (dash, self.end),
        };
        self.remove(to, from)?;
        self.end = to;
        self.next = self.start;
        Ok(())
    }

    fn remove(&mut self, from: usize, to: usize) -> Step<()> {
        let tail = self.range(to, self.len)?;
        self.len = from + tail.len();
        self.buf.copy_within(tail, from);
        Ok(())
    }

    /// Goes to the next subtag, removing those that no tag can hold. Answers
    /// where the subtag before it ended.
    fn scan(&mut self) -> Step<usize> {
        let before = self.end;
        self.token = 0..0;
        self.start = self.next;
        while self.next < self.len {
            let rest = &self.buf[self.next..self.len];
            match rest.iter().position(|&b| b == b'-') {
                Some(n) => {
                    self.end = self.next + n;
                    self.next = self.end + 1;
                }
                None => (self.end, self.next) = (self.len, self.len),
            }
            let token = self.range(self.start, self.end)?;
            let is_subtag = self.buf[token.clone()]
                .iter()
                .all(u8::is_ascii_alphanumeric);
            if (1..=8).contains(&token.len()) && is_subtag {
                self.token = token;
                return Ok(before);
            }
            self.fail(TagError::Syntax);
            self.remove_token()?;
        }
        if self.len > 0 && self.buf[self.len - 1] == b'-' {
            self.fail(TagError::Syntax);
            self.len -= 1;
        }
        Ok(before)
    }

    /// Scans past the subtags of `min` letters or more that follow, and
    /// answers where the last ended.
    fn skip(&mut self, min: usize) -> Step<usize> {
        let mut end = self.end;
        self.scan()?;
        while self.token.len() >= min {
            end = self.end;
            self.scan()?;
        }
        Ok(end)
    }

    /// Reads the language, script, region and variants, and answers where
    /// they end. With `extended`, a language named after a macro language
    /// (`zh-yue`) replaces it.
    fn tag(&mut self, extended: bool) -> Step<(Tag, usize)> {
        let mut tag = Tag::default();
        let found = lang_id(&mut self.buf[self.token.clone()]);
        tag.lang = self.known(found);
        self.replace(&lang_text(tag.lang))?;
        let lang_at = self.start;
        let mut end = self.scan()?;
        while self.token.len() == 3 && is_letter(self.token()[0]) {
            if extended {
                let found = lang_id(&mut self.buf[self.token.clone()]);
                let lang = self.known(found);
                if lang != 0 {
                    tag.lang = lang;
                    let text = lang_text(lang) + "-";
                    self.write(lang_at, text.as_bytes())?;
                    self.start = lang_at + text.len();
                }
                self.remove_token()?;
            }
            end = self.scan()?;
        }
        if self.token.len() == 4 && is_letter(self.token()[0]) {
            let found = script_id(&mut self.buf[self.token.clone()]);
            tag.script = self.known(found);
            if tag.script == 0 {
                self.remove_token()?;
            }
            end = self.scan()?;
        }
        if (2..=3).contains(&self.token.len()) {
            let found = region_id(&mut self.buf[self.token.clone()]);
            tag.region = self.known(found);
            if tag.region == 0 {
                self.remove_token()?;
            } else {
                self.replace(&region_text(tag.region))?;
            }
            end = self.scan()?;
        }
        self.lower(self.start, self.len)?;
        tag.variants_at = end;
        end = self.variants(end)?;
        tag.extensions_at = end;
        Ok((tag, end))
    }

    /// Reads the variants, puts them in order and answers where they end.
    fn variants(&mut self, mut end: usize) -> Step<usize> {
        const MOST: usize = 8;
        let start = self.start;
        let mut found: Vec<(u8, Range<usize>)> = Vec::new();
        let mut last = None;
        let mut unsorted = false;
        while self.token.len() >= 4 {
            let place = VARIANT
                .binary_search_by_key(&self.token(), |(name, _)| name.as_bytes())
                .map(|i| VARIANT[i].1);
            if let Ok(place) = place {
                found.push((place, self.token.clone()));
                if !unsorted {
                    if last < Some(place) {
                        last = Some(place);
                    } else {
                        unsorted = true;
                        if found.len() > MOST {
                            break;
                        }
                    }
                }
                end = self.end;
            } else {
                self.fail(TagError::unknown(self.token()));
                self.remove_token()?;
            }
            self.scan()?;
        }
        if unsorted {
            found.sort_by_key(|(place, _)| *place);
            found.dedup_by_key(|(place, _)| *place);
            let parts: Vec<Range<usize>> = found.into_iter().map(|(_, range)| range).collect();
            let text = self.join(&parts);
            self.resize(start, end, text.len())?;
            self.write(self.start, &text)?;
            end = self.end;
        }
        Ok(end)
    }

    /// Reads the extensions to the end of the text and puts them in order.
    fn extensions(&mut self) -> Step<()> {
        let start = self.start;
        let mut found: Vec<Range<usize>> = Vec::new();
        let mut private = None;
        while self.token.len() == 1 {
            let at = self.start;
            let is_private = self.token() == b"x";
            let end = self.extension()?;
            let extension = self.range(at, end)?;
            if extension.len() < if is_private { 3 } else { 4 } {
                self.fail(TagError::Syntax);
                continue;
            }
            if start == at && (is_private || self.start == self.len) {
                self.len = end;
                return Ok(());
            }
            if is_private {
                private = Some(extension);
                break;
            }
            found.push(extension);
        }
        found.sort_by_key(|range| self.buf[range.start]);
        found.extend(private);
        let text = self.join(&found);
        if text.is_empty() {
            // The `-` before the extensions goes too.
            self.len = start.saturating_sub(1);
            return Ok(());
        }
        self.buf.truncate(start);
        self.buf.extend(text);
        self.len = self.buf.len();
        Ok(())
    }

    /// Reads one extension and answers where it ends.
    fn extension(&mut self) -> Step<usize> {
        let (start, mut end) = (self.start, self.end);
        match self.token() {
            b"u" => {
                end = self.attributes(end)?;
                self.keys(end)
            }
            b"t" => {
                self.scan()?;
                if (2..=3).contains(&self.token.len()) && is_letter(self.token()[1]) {
                    (_, end) = self.tag(false)?;
                    self.lower(start, end)?;
                }
                while self.token.len() == 2 && !is_letter(self.token()[1]) {
                    end = self.skip(3)?;
                }
                Ok(end)
            }
            b"x" => self.skip(1),
            _ => self.skip(2),
        }
    }

    /// Reads the attributes that start a `-u-` extension whose letter ends at
    /// `end`, puts them in order and answers where they end.
    fn attributes(&mut self, mut end: usize) -> Step<usize> {
        let start = end + 1;
        let mut found = Vec::new();
        self.scan()?;
        while self.token.len() > 2 {
            found.push(self.token.clone());
            end = self.end;
            self.scan()?;
        }
        if !found.is_empty() {
            found.sort_by(|a, b| {
                let key = |r: &Range<usize>| &self.buf[r.start..r.start + 3];
                key(a).cmp(key(b))
            });
            let text = self.join(&found);
            self.write(start, &text)?;
        }
        Ok(end)
    }

    /// Reads the keys of a `-u-` extension, each with its type, after its
    /// attributes. Answers where they end. Keys out of order are read again
    /// from the first and put in order.
    fn keys(&mut self, mut end: usize) -> Step<usize> {
        let start = end + 1;
        let mut last: Vec<u8> = Vec::new();
        while self.token.len() == 2 {
            let key = self.token.clone();
            end = self.key_type()?;
            if self.buf[key.clone()] > last[..] && self.error.is_none() {
                last = self.buf[key].to_vec();
                continue;
            }
            self.next = start;
            let mut found = Vec::new();
            self.scan()?;
            while self.token.len() == 2 {
                let at = self.start;
                end = self.key_type()?;
                found.push(self.range(at, end)?);
            }
            let text = self.sorted_keys(found);
            let new_end = start + text.len();
            if new_end < end {
                self.remove(new_end, end)?;
                let shift = |at: usize| at.checked_sub(end - new_end).ok_or(TagError::Syntax);
                (self.next, self.start) = (shift(self.next)?, shift(self.start)?);
                self.end = shift(self.end)?;
                end = new_end;
            }
            self.write(start, &text)?;
            break;
        }
        Ok(end)
    }

    /// Scans past a key and its type, and answers where they end.
    fn key_type(&mut self) -> Step<usize> {
        let mut end = self.end;
        self.scan()?;
        while end < self.end && self.token.len() > 2 {
            end = self.end;
            self.scan()?;
        }
        Ok(end)
    }

    /// Keys with their types in order, each key once.
    fn sorted_keys(&mut self, mut found: Vec<Range<usize>>) -> Vec<u8> {
        let key = |r: &Range<usize>| r.start..r.start + 2;
        found.sort_by(|a, b| self.buf[key(a)].cmp(&self.buf[key(b)]));
        let mut kept: Vec<Range<usize>> = Vec::new();
        for range in found {
            match kept.last() {
                Some(last) if self.buf[key(last)] == self.buf[key(&range)] => {
                    if self.buf[last.clone()] != self.buf[range] {
                        self.fail(TagError::DuplicateKey);
                    }
                }
                _ => kept.push(range),
            }
        }
        self.join(&kept)
    }
}
