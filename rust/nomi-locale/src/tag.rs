//! A language tag: the numbers of its subtags, its text and its canonical
//! form (x/text's language, internal/language and internal/language/compact).

use crate::scan::{self, Scanner, TagError};
use crate::tables::*;

/// How a language in [`LANG_ALIAS`] is replaced.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Alias {
    Deprecated,
    Macro,
    Legacy,
}

/// What of a tag [`Tag::canonicalize`] replaces. Deprecated subtags always
/// are, and [`Canon::Parse`] replaces legacy languages too.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Canon {
    /// Deprecated subtags, and a language by the one it is part of.
    DeprecatedAndMacro,
    /// Deprecated subtags and legacy languages: what parsing does.
    Parse,
    /// [`Canon::Parse`], and a language by the one it is part of.
    Match,
    /// [`Canon::Match`], and no script a language is written in anyway.
    All,
}

/// The language, script and region are the tables' numbers, 0 for none.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Tag {
    pub lang: u16,
    pub script: u16,
    pub region: u16,
    /// Where the variants and the extensions start in `text`, each with the
    /// `-` before it.
    pub variants_at: usize,
    pub extensions_at: usize,
    /// The whole tag, when it has more than the three subtags.
    pub text: String,
}

/// The first entry whose first bytes are `key`, and those after it with the
/// same first bytes, each with its index.
fn starting<'a>(
    table: &'static [[u8; 4]],
    key: &'a [u8],
) -> impl Iterator<Item = (usize, &'static [u8; 4])> + 'a {
    let first = table.partition_point(|code| &code[..key.len()] < key);
    (first..)
        .zip(&table[first..])
        .take_while(move |(_, code)| code.starts_with(key))
}

/// Writes `s` in the case of `form`, or stops at a byte that is no letter.
fn fix_case(form: &[u8], s: &mut [u8]) -> Result<(), TagError> {
    if form.len() != s.len() {
        return Err(TagError::Syntax);
    }
    for (c, f) in s.iter_mut().zip(form) {
        if !c.is_ascii_alphabetic() {
            return Err(TagError::Syntax);
        }
        *c = if f.is_ascii_uppercase() {
            c.to_ascii_uppercase()
        } else {
            c.to_ascii_lowercase()
        };
    }
    Ok(())
}

/// The number of a language of two or three letters, which it writes in
/// lower case.
pub(crate) fn lang_id(s: &mut [u8]) -> Result<u16, TagError> {
    if s.len() == 2 {
        fix_case(b"zz", s)?;
        return match starting(LANG, s).next() {
            Some((i, code)) if code[3] != 0 => Ok(i as u16),
            _ => Err(TagError::unknown(s)),
        };
    }
    fix_case(b"und", s)?;
    if let Some((i, _)) = starting(LANG, &s[..2]).find(|(_, c)| c[3] == 0 && c[2] == s[2]) {
        let i = i as u16;
        return Ok(if i == LANG_UND { 0 } else { i });
    }
    if let Some((_, id)) = LANG_ALT.iter().find(|(code, _)| code == s) {
        return Ok(*id);
    }
    let n = s.iter().fold(0, |n, c| n * 26 + usize::from(c - b'a'));
    if LANG_NO_INDEX[n / 8] & (1 << (n % 8)) != 0 {
        return Ok(n as u16 + LANG_OFFSET);
    }
    match starting(LANG, &s[..1]).find(|(_, c)| c[2..] == s[1..]) {
        Some((i, _)) => Ok(i as u16),
        None => Err(TagError::unknown(s)),
    }
}

pub(crate) fn lang_text(id: u16) -> String {
    if id == 0 {
        return "und".to_string();
    }
    if let Some(n) = id.checked_sub(LANG_OFFSET) {
        let letter = |n: u16| char::from(b'a' + (n % 26) as u8);
        return [letter(n / 676), letter(n / 26), letter(n)]
            .iter()
            .collect();
    }
    let code = &LANG[usize::from(id)];
    text(if code[3] == 0 { &code[..3] } else { &code[..2] })
}

/// The number of a script, which it writes in title case.
pub(crate) fn script_id(s: &mut [u8]) -> Result<u16, TagError> {
    fix_case(b"Zzzz", s)?;
    match starting(SCRIPT, s).next() {
        Some((i, _)) => Ok(i as u16),
        None => Err(TagError::unknown(s)),
    }
}

pub(crate) fn script_text(id: u16) -> String {
    text(&SCRIPT[usize::from(if id == 0 { ZZZZ } else { id })])
}

/// The number of a region of two or three letters, which it writes in upper
/// case, or of three digits.
pub(crate) fn region_id(s: &mut [u8]) -> Result<u16, TagError> {
    if s.len() == 3 && scan::is_letter(s[0]) {
        fix_case(b"ZZZ", s)?;
        if let Some((i, _)) = starting(REGION, &s[..1]).find(|(_, c)| c[2..] == s[1..]) {
            return Ok(i as u16 + REGION_OFFSET);
        }
        return match REGION_ALT.iter().find(|(code, _)| code == s) {
            Some((_, id)) => Ok(*id),
            None => Err(TagError::unknown(s)),
        };
    }
    if s.len() == 3 && s.iter().all(u8::is_ascii_digit) {
        return region_of_m49(s.iter().fold(0, |n, c| n * 10 + u16::from(c - b'0')));
    }
    fix_case(b"ZZ", s)?;
    match starting(REGION, s).next() {
        Some((i, _)) => Ok(i as u16 + REGION_OFFSET),
        None => Err(TagError::unknown(s)),
    }
}

/// The region of an M.49 code. An unknown one is an error that names no
/// subtag, and one past the last code of the table is a malformed tag.
fn region_of_m49(n: u16) -> Result<u16, TagError> {
    const REGION_BITS: u16 = 9;
    if n == 0 {
        return Err(TagError::unknown(b""));
    }
    let block = usize::from(n >> 7);
    let (start, end) = (M49_INDEX[block], M49_INDEX[block + 1]);
    let codes = &FROM_M49[usize::from(start)..usize::from(end)];
    let low = n << REGION_BITS;
    let at = usize::from(start) + codes.partition_point(|&code| code < low);
    let found = *FROM_M49.get(at).ok_or(TagError::Syntax)?;
    if found >> REGION_BITS != low >> REGION_BITS {
        return Err(TagError::unknown(b""));
    }
    Ok(found & ((1 << REGION_BITS) - 1))
}

pub(crate) fn region_text(id: u16) -> String {
    if id == 0 {
        return "ZZ".to_string();
    }
    match id.checked_sub(REGION_OFFSET) {
        None => format!("{:03}", GROUP_M49[usize::from(id)]),
        Some(i) => text(&REGION[usize::from(i)][..2]),
    }
}

/// The text of a code of a table, which is ASCII.
fn text(code: &[u8]) -> String {
    code.iter().copied().map(char::from).collect()
}

fn find_alias<T: Copy>(table: &[T], id: u16, from: impl Fn(&T) -> u16) -> Option<T> {
    table.binary_search_by_key(&id, from).ok().map(|i| table[i])
}

impl Tag {
    /// A tag of a language alone.
    pub fn of_lang(lang: u16) -> Tag {
        Tag {
            lang,
            ..Tag::default()
        }
    }

    /// Reads a tag in its canonical form. A tag that is malformed anywhere
    /// answers [`TagError::Syntax`], and else its first unknown subtag.
    pub fn parse(s: &str) -> Result<Tag, TagError> {
        let mut tag = Tag::parse_raw(s)?;
        if tag.canonicalize(Canon::Parse) {
            tag.remake_text()?;
        }
        tag.kept()
    }

    /// Reads a tag without replacing its subtags.
    fn parse_raw(s: &str) -> Result<Tag, TagError> {
        if let Some(other) = grandfathered(s) {
            return Tag::parse_raw(other);
        }
        scan::parse(Scanner::new(s)?)
    }

    /// Replaces the subtags `canon` says to, and answers whether it did.
    /// The text is as it was: see [`Tag::remake_text`].
    pub fn canonicalize(&mut self, canon: Canon) -> bool {
        let mut changed = false;
        if canon == Canon::All && self.suppressed_script() == self.script {
            self.script = 0;
            changed = true;
        }
        while let Some((_, to, kind)) = find_alias(LANG_ALIAS, self.lang, |a| a.0) {
            match kind {
                Alias::Legacy if canon != Canon::DeprecatedAndMacro => {
                    if self.lang == SH && self.script == 0 {
                        self.script = LATN;
                    }
                }
                Alias::Macro if canon != Canon::Parse => {}
                Alias::Deprecated => {
                    if self.lang == MO && self.region == 0 {
                        self.region = MD;
                    }
                }
                _ => break,
            }
            self.lang = to;
            changed = true;
            if kind != Alias::Deprecated {
                break;
            }
        }
        if self.script == QAAI {
            self.script = ZINH;
            changed = true;
        }
        if let Some((_, to)) = find_alias(REGION_ALIAS, self.region, |a| a.0) {
            self.region = to;
            changed = true;
        }
        changed
    }

    /// The script the language is written in unless a tag says otherwise, or
    /// 0.
    pub fn suppressed_script(&self) -> u16 {
        SUPPRESS_SCRIPT
            .get(usize::from(self.lang))
            .map_or(0, |&s| u16::from(s))
    }

    pub fn same_subtags(&self, other: &Tag) -> bool {
        (self.lang, self.script, self.region) == (other.lang, other.script, other.region)
    }

    /// Whether the whole tag is an `x-` extension.
    pub fn is_private_use(&self) -> bool {
        !self.text.is_empty() && self.variants_at == 0
    }

    /// The language, script and region as text.
    fn core(&self) -> String {
        let mut out = lang_text(self.lang);
        if self.script != 0 {
            out = out + "-" + &script_text(self.script);
        }
        if self.region != 0 {
            out = out + "-" + &region_text(self.region);
        }
        out
    }

    /// Writes the text again after a change of the language, script or
    /// region.
    fn remake_text(&mut self) -> Result<(), TagError> {
        if self.text.is_empty() {
            return Ok(());
        }
        let extra = self.slice(self.variants_at, self.text.len())?;
        let private = extra.strip_prefix('-').unwrap_or(extra);
        if self.same_subtags(&Tag::default()) && private.starts_with("x-") {
            self.text = private.to_string();
            (self.variants_at, self.extensions_at) = (0, 0);
            return Ok(());
        }
        let core = self.core();
        let variants = self.extensions_at.saturating_sub(self.variants_at);
        let text = format!("{core}-{private}");
        (self.variants_at, self.extensions_at) = (core.len(), core.len() + variants);
        self.text = text;
        Ok(())
    }

    fn slice(&self, from: usize, to: usize) -> Result<&str, TagError> {
        self.text.get(from..to).ok_or(TagError::Syntax)
    }

    /// The variants, without the `-` before the first.
    pub fn variants(&self) -> impl Iterator<Item = &str> {
        let all = if self.variants_at == 0 {
            ""
        } else {
            self.slice(self.variants_at, self.extensions_at)
                .unwrap_or("")
        };
        all.split('-').skip(1)
    }

    /// The variants, or the whole of a private use tag.
    pub fn variants_or_private_use(&self) -> &str {
        let end = if self.extensions_at > 0 {
            self.extensions_at
        } else {
            self.text.len()
        };
        self.slice(self.variants_at, end).unwrap_or("")
    }

    /// The tag x/text has a number for that it takes this one for, if any.
    ///
    /// It packs the script in 8 bits beside the language. The six scripts
    /// past those (`Zmth`, `Zsye`, `Zsym`, `Zxxx`, `Zyyy`, `Zzzz`) spill over
    /// into the language, so it takes `sv-Zmth` for `sw`.
    fn compact(&self) -> Option<Tag> {
        if self.text.is_empty() {
            let core =
                u32::from(self.lang) << 20 | u32::from(self.script) << 12 | u32::from(self.region);
            let known = self.lang < LANG_OFFSET && COMPACT.binary_search(&core).is_ok();
            return known.then(|| Tag {
                lang: (core >> 20) as u16,
                script: (core >> 12 & 0xff) as u16,
                region: (core & 0xfff) as u16,
                ..Tag::default()
            });
        }
        let special = COMPACT_SPECIAL.contains(&self.text.as_str());
        Tag::parse_raw(&self.text)
            .ok()
            .filter(|tag| special && tag == self)
    }

    /// The tag as x/text keeps it: the tag it has a number for, or the tag as
    /// it is.
    ///
    /// One whose only other part is an `rg` region override
    /// (`en-US-u-rg-gbzzzz`) is kept as the numbers of the tag and of the tag
    /// with that region. The override of a tag by its own region is lost, and
    /// so is what follows the region.
    fn kept(self) -> Result<Tag, TagError> {
        const KEY: &str = "rg";
        let kind = self.type_for_key(KEY)?;
        let code = kind.strip_suffix("zzzz").filter(|code| code.len() == 2);
        let region = code.and_then(|code| region_id(&mut code.to_string().into_bytes()).ok());
        let Some(region) = region else {
            return Ok(self.compact().unwrap_or(self));
        };
        let plain = self.without_key(KEY)?;
        let mut there = plain.clone();
        there.region = region;
        let (Some(plain), Some(there)) = (plain.compact(), there.compact()) else {
            return Ok(self);
        };
        if plain == there {
            return Ok(plain);
        }
        let core = plain.core();
        let override_by = region_text(there.region).to_lowercase();
        Ok(Tag {
            variants_at: core.len(),
            extensions_at: core.len(),
            text: format!("{core}-u-{KEY}-{override_by}zzzz"),
            ..plain
        })
    }

    /// The first part of a key's type in the `-u-` extension, or "".
    pub fn type_for_key(&self, key: &str) -> Result<&str, TagError> {
        let (_, start, end) = self.find_key(key)?;
        let kind = self.slice(start, end)?;
        Ok(kind.split('-').next().unwrap_or(""))
    }

    /// The tag without a key of its `-u-` extension.
    fn without_key(&self, key: &str) -> Result<Tag, TagError> {
        let mut out = self.clone();
        let (mut start, kind, end) = self.find_key(key)?;
        if start == kind {
            return Ok(out);
        }
        let s = self.text.as_bytes();
        let ends_extension = end == s.len() || s.get(end + 2) == Some(&b'-');
        if s.get(start.wrapping_sub(2)) == Some(&b'-') && ends_extension {
            // The key is all the extension has.
            start -= 2;
        }
        if start == self.variants_at && end == s.len() {
            out.text.clear();
            (out.variants_at, out.extensions_at) = (0, 0);
        } else {
            out.text = self.slice(0, start)?.to_string() + self.slice(end, s.len())?;
        }
        Ok(out)
    }

    /// Where a key of the `-u-` extension starts, where its type does and
    /// where it ends: three times one place when the tag does not have it.
    fn find_key(&self, key: &str) -> Result<(usize, usize, usize), TagError> {
        let s = self.text.as_bytes();
        let mut p = self.extensions_at;
        if p == s.len() || p == 0 {
            return Ok((p, p, p));
        }
        p += 1;
        loop {
            match *s.get(p).ok_or(TagError::Syntax)? {
                b'u' => break,
                c if c > b'u' => return Ok((p - 1, p - 1, p - 1)),
                _ => p = next_extension(s, p),
            }
            if p == s.len() {
                return Ok((p, p, p));
            }
            p += 1;
        }
        p += 1;
        let (mut start, mut kind) = (0, 0);
        let mut current: &[u8] = b"";
        loop {
            let end = p;
            p += 1;
            while p < s.len() && s[p] != b'-' {
                p += 1;
            }
            let n = p - end - 1;
            if n <= 2 && current == key.as_bytes() {
                return Ok((start, if kind < end { kind + 1 } else { kind }, end));
            }
            match n {
                0 | 1 => return Ok((end, end, end)),
                2 => {
                    current = &s[end + 1..p];
                    if current > key.as_bytes() {
                        return Ok((end, end, end));
                    }
                    (start, kind) = (end, p);
                }
                _ => {}
            }
        }
    }
}

/// Where the next extension after `p` starts: the `-` of a subtag of one
/// letter.
fn next_extension(s: &[u8], mut p: usize) -> usize {
    while p + 3 < s.len() {
        if s[p] != b'-' {
            p += 1;
        } else if s[p + 2] == b'-' {
            return p;
        } else {
            p += 3;
        }
    }
    s.len()
}

/// The tag a whole tag is read as, when it is one of [`GRANDFATHERED`].
///
/// x/text's parser compares the low byte of each character, at the place where
/// its UTF-8 starts, in 11 bytes that are 0 elsewhere. A character past ASCII
/// thus reads as a letter when it is the last, and zeros at the end are not
/// seen.
fn grandfathered(s: &str) -> Option<&'static str> {
    let mut key = [0; 11];
    if s.len() > key.len() {
        return None;
    }
    for (i, c) in s.char_indices() {
        key[i] = match c {
            '_' => b'-',
            c => c.to_ascii_lowercase() as u32 as u8,
        };
    }
    let end = key.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let found = GRANDFATHERED
        .iter()
        .find(|(tag, _)| tag.as_bytes() == &key[..end])?;
    Some(found.1)
}

impl std::fmt::Display for Tag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.text.is_empty() {
            f.write_str(&self.core())
        } else {
            f.write_str(&self.text)
        }
    }
}
