//! Reads an HTML template: which part of a page each slot is in, and what is
//! wrong with the markup around them.
//!
//! A template is the text between its slots, in order. The reader goes over
//! it a byte at a time, as a browser's tokenizer does, and stands somewhere
//! in the markup when a part ends. Where it stands decides how the value of
//! the slot there is escaped.

use std::fmt::Write;

use crate::elaborate::Attribute;

/// The elements of HTML.
const HTML: &str = "\
    a abbr address area article aside audio b base bdi bdo blockquote body br button canvas \
    caption cite code col colgroup data datalist dd del details dfn dialog div dl dt em embed \
    fieldset figcaption figure footer form h1 h2 h3 h4 h5 h6 head header hgroup hr html i \
    iframe img input ins kbd label legend li link main map mark menu meta meter nav noscript \
    object ol optgroup option output p picture pre progress q rp rt ruby s samp script search \
    section select slot small source span strong style sub summary sup table tbody td template \
    textarea tfoot th thead time title tr track u ul var video wbr";

/// The elements that hold nothing and have no end tag.
const VOID: &str = "\
    area base br col embed hr img input link meta source track wbr";

/// The elements of SVG, in lower case as tags are compared.
const SVG: &str = "\
    svg a animate animatemotion animatetransform circle clippath defs desc ellipse feblend \
    fecolormatrix fecomponenttransfer fecomposite feconvolvematrix fediffuselighting \
    fedisplacementmap fedistantlight fedropshadow feflood fefunca fefuncb fefuncg fefuncr \
    fegaussianblur feimage femerge femergenode femorphology feoffset fepointlight \
    fespecularlighting fespotlight fetile feturbulence filter foreignobject g image line \
    lineargradient marker mask metadata mpath path pattern polygon polyline radialgradient \
    rect script set stop style switch symbol text textpath title tspan use view";

/// The elements of MathML.
const MATHML: &str = "\
    math maction annotation annotation-xml menclose merror mfenced mfrac mi mmultiscripts mn \
    mo mover mpadded mphantom mprescripts mroot mrow ms mspace msqrt mstyle msub msubsup msup \
    mtable mtd mtext mtr munder munderover none semantics";

/// The attributes whose value is a URL.
const URLS: &str = "\
    action background cite formaction href icon longdesc manifest poster profile src usemap \
    xmlns";

/// The part of a page a slot is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Context {
    /// An element's content.
    Text,
    /// The content of a `<title>` or a `<textarea>`, which holds no elements.
    PlainText,
    /// A quoted attribute's value.
    Attribute,
    UrlStart,
    UrlPath,
    UrlQuery,
    UrlFragment,
    Css,
    /// A whole value without quotes, which may leave its attribute out.
    OptionalAttribute(Attribute),
}

/// A place in a template's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct At {
    pub part: usize,
    pub offset: usize,
}

pub(crate) struct Fault {
    pub at: At,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Text,
    PlainText,
    /// In a `<script>` or a `<style>`.
    Raw,
    Comment,
    Doctype,
    /// After `<`.
    TagOpen,
    /// After `</`.
    EndTagOpen,
    TagName,
    EndTagName,
    /// In the space before an end tag's `>`.
    AfterEndTagName,
    /// Between attributes.
    InTag,
    AttributeName,
    /// In the space after an attribute's name.
    AfterAttributeName,
    /// After `=`.
    BeforeValue,
    /// In a value with this quote around it.
    Quoted(u8),
    Bare,
    /// After the slot of an optional attribute.
    AfterOptional,
    /// After a `/` in a tag.
    Slash,
}

struct Open {
    name: String,
    at: At,
    /// Whether it is an `<svg>` or a `<math>`, or in one.
    foreign: bool,
}

struct Reader<'t> {
    parts: &'t [String],
    /// The line a place is on.
    line: &'t dyn Fn(At) -> u32,
    at: At,
    state: State,
    stack: Vec<Open>,
    tag: String,
    tag_at: At,
    end_tag: String,
    attribute: String,
    /// Whether the attribute's name is written in this part, with space
    /// before it.
    spaced: bool,
    /// Where the attribute starts in this part, with the space before it.
    attribute_at: usize,
    /// Where the space before the reader starts, between attributes.
    space: Option<usize>,
    /// The attribute's value so far, with a NUL for each slot.
    value: String,
    /// The element whose text is being read as text alone.
    raw: String,
    /// Whether anything but space has come, before which only a doctype may.
    begun: bool,
    slots: Vec<Context>,
    faults: Vec<Fault>,
}

/// The context of each slot between `parts`, or what is wrong with them.
/// `line` says what line a place is on.
pub(crate) fn read(parts: &[String], line: &dyn Fn(At) -> u32) -> Result<Vec<Context>, Vec<Fault>> {
    let start = At { part: 0, offset: 0 };
    let mut reader = Reader {
        parts,
        line,
        at: start,
        state: State::Text,
        stack: Vec::new(),
        tag: String::new(),
        tag_at: start,
        end_tag: String::new(),
        attribute: String::new(),
        spaced: false,
        attribute_at: 0,
        space: None,
        value: String::new(),
        raw: String::new(),
        begun: false,
        slots: Vec::new(),
        faults: Vec::new(),
    };
    for (i, part) in parts.iter().enumerate() {
        reader.at = At { part: i, offset: 0 };
        reader.space = None;
        reader.spaced = false;
        while let Some(&c) = part.as_bytes().get(reader.at.offset) {
            reader.step(part, c);
        }
        if i + 1 < parts.len() {
            reader.slot();
        }
    }
    reader.finish();
    if reader.faults.is_empty() {
        Ok(reader.slots)
    } else {
        Err(reader.faults)
    }
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

/// `text` from `from`, which may be in the middle of a character.
fn rest(text: &str, from: usize) -> &[u8] {
    text.as_bytes().get(from..).unwrap_or_default()
}

fn starts_with(text: &[u8], with: &str) -> bool {
    text.get(..with.len())
        .is_some_and(|x| x.eq_ignore_ascii_case(with.as_bytes()))
}

impl Reader<'_> {
    fn fault(&mut self, at: At, message: String) {
        self.faults.push(Fault { at, message });
    }

    fn foreign(&self) -> bool {
        self.stack.last().is_some_and(|x| x.foreign)
    }

    fn go(&mut self, state: State) {
        self.state = state;
        self.at.offset += 1;
    }

    /// Goes back among a tag's attributes, with or without space there.
    fn in_tag(&mut self, space: bool) {
        self.space = space.then_some(self.at.offset);
        self.go(State::InTag);
    }

    fn start_tag_ends(&mut self, slash: bool) {
        self.end_start_tag(slash);
        self.at.offset += 1;
    }

    fn step(&mut self, text: &str, c: u8) {
        let shown = text.get(self.at.offset..).and_then(|x| x.chars().next());
        let shown = shown.unwrap_or(' ');
        match self.state {
            State::Text => {
                if c == b'<' {
                    self.tag_at = self.at;
                    self.go(State::TagOpen);
                } else {
                    self.begun |= !is_space(c);
                    self.at.offset += 1;
                }
            }
            State::TagOpen => match c {
                _ if c.is_ascii_alphabetic() => {
                    self.tag.clear();
                    self.state = State::TagName;
                }
                b'/' => self.go(State::EndTagOpen),
                b'!' => self.declaration(text),
                b'?' => {
                    let message = "`<?` is not HTML; a template holds elements, text and comments";
                    self.fault(self.tag_at, message.to_string());
                    self.skip_tag(text);
                }
                _ => {
                    self.begun = true;
                    self.state = State::Text;
                }
            },
            State::EndTagOpen => {
                if c.is_ascii_alphabetic() {
                    self.end_tag.clear();
                    self.state = State::EndTagName;
                    return;
                }
                let message = "`</` begins an end tag, and an end tag is a name and `>`";
                self.fault(self.tag_at, message.to_string());
                self.skip_tag(text);
            }
            State::TagName => match c {
                _ if is_space(c) => {
                    self.named();
                    self.in_tag(true);
                }
                b'>' => {
                    self.named();
                    self.start_tag_ends(false);
                }
                b'/' => {
                    self.named();
                    self.go(State::Slash);
                }
                _ => {
                    self.tag.push(shown.to_ascii_lowercase());
                    self.at.offset += shown.len_utf8();
                }
            },
            State::EndTagName => match c {
                _ if is_space(c) => self.go(State::AfterEndTagName),
                b'>' => {
                    self.at.offset += 1;
                    self.close();
                }
                _ => {
                    self.end_tag.push(shown.to_ascii_lowercase());
                    self.at.offset += shown.len_utf8();
                }
            },
            State::AfterEndTagName => {
                if c == b'>' {
                    self.at.offset += 1;
                    self.close();
                } else if is_space(c) {
                    self.at.offset += 1;
                } else {
                    let message =
                        format!("an end tag has no attributes: write `</{}>`", self.end_tag);
                    self.fault(self.at, message);
                    self.skip_tag(text);
                    self.close();
                }
            }
            State::InTag | State::AfterAttributeName => match c {
                _ if is_space(c) => {
                    self.space.get_or_insert(self.at.offset);
                    self.at.offset += 1;
                }
                b'>' => self.start_tag_ends(false),
                b'/' => self.go(State::Slash),
                b'=' if self.state == State::AfterAttributeName => self.go(State::BeforeValue),
                b'"' | b'\'' | b'<' | b'=' => {
                    let message = format!(
                        "unexpected `{shown}` in `<{}>`: an attribute is a name, and `=` and a value",
                        self.tag
                    );
                    self.fault(self.at, message);
                    self.at.offset += 1;
                }
                _ => {
                    if self.state == State::InTag && self.space.is_none() && !self.spaced {
                        let name = String::from_utf8_lossy(rest(text, self.at.offset)).into_owned();
                        let ends = |x: char| {
                            x.is_ascii() && (is_space(x as u8) || matches!(x, '=' | '>' | '/'))
                        };
                        let name = name.split(ends).next().unwrap_or_default();
                        let tag = &self.tag;
                        let message =
                            format!("put a space before the attribute `{name}` in `<{tag}>`");
                        self.fault(self.at, message);
                    }
                    self.attribute.clear();
                    let space = self.space.take();
                    self.spaced = space.is_some();
                    self.attribute_at = space.unwrap_or_default();
                    self.state = State::AttributeName;
                }
            },
            State::AttributeName => match c {
                _ if is_space(c) => {
                    self.space.get_or_insert(self.at.offset);
                    self.go(State::AfterAttributeName);
                }
                b'=' => self.go(State::BeforeValue),
                b'>' | b'/' => {
                    // `<input disabled/>` needs no space before the `/`.
                    self.state = State::InTag;
                    self.space = None;
                    self.spaced = true;
                }
                b'"' | b'\'' | b'<' => {
                    let message = format!("unexpected `{shown}` in an attribute's name");
                    self.fault(self.at, message);
                    self.at.offset += 1;
                }
                _ => {
                    self.attribute.push(shown);
                    self.at.offset += shown.len_utf8();
                }
            },
            State::BeforeValue => match c {
                _ if is_space(c) => self.at.offset += 1,
                b'"' | b'\'' => {
                    self.value.clear();
                    self.go(State::Quoted(c));
                }
                b'>' => {
                    let message = format!("`{}=` has no value", self.attribute);
                    self.fault(self.at, message);
                    self.start_tag_ends(false);
                }
                _ => {
                    self.value.clear();
                    self.state = State::Bare;
                }
            },
            State::Quoted(quote) => {
                if c == quote {
                    self.spaced = false;
                    self.in_tag(false);
                } else {
                    self.value.push(shown);
                    self.at.offset += shown.len_utf8();
                }
            }
            State::Bare => match c {
                _ if is_space(c) => self.in_tag(true),
                b'>' => self.start_tag_ends(false),
                b'"' | b'\'' | b'<' | b'=' | b'`' => {
                    let message = format!(
                        "unexpected `{shown}` in an unquoted attribute value; quote the value"
                    );
                    self.fault(self.at, message);
                    self.at.offset += 1;
                }
                _ => self.at.offset += 1,
            },
            State::AfterOptional => match c {
                _ if is_space(c) => self.in_tag(true),
                b'>' => self.start_tag_ends(false),
                b'/' => self.go(State::Slash),
                _ => {
                    let part = self.at.part.saturating_sub(1);
                    let at = At {
                        part,
                        offset: self.parts[part].len(),
                    };
                    self.quote_it(at);
                    self.state = State::Bare;
                }
            },
            State::Slash => match c {
                b'>' => self.start_tag_ends(true),
                _ if is_space(c) => self.at.offset += 1,
                _ => {
                    self.fault(self.at, "a `/` in a tag is followed by `>`".to_string());
                    self.state = State::InTag;
                    self.space = None;
                    self.spaced = true;
                }
            },
            State::PlainText | State::Raw => {
                if c == b'<' && self.closes_raw(text) {
                    self.tag_at = self.at;
                    self.at.offset += 2;
                    self.end_tag.clear();
                    self.state = State::EndTagName;
                } else {
                    self.at.offset += 1;
                }
            }
            State::Comment => {
                if starts_with(rest(text, self.at.offset), "-->") {
                    self.at.offset += 3;
                    self.state = State::Text;
                } else {
                    self.at.offset += 1;
                }
            }
            State::Doctype => {
                let next = if c == b'>' {
                    State::Text
                } else {
                    State::Doctype
                };
                self.go(next);
            }
        }
    }

    /// What follows `<!`.
    fn declaration(&mut self, text: &str) {
        let after = rest(text, self.at.offset);
        if starts_with(after, "!--") {
            self.begun = true;
            self.at.offset += 3;
            self.state = State::Comment;
            return;
        }
        if !starts_with(after, "!DOCTYPE") {
            let message = "`<!` begins only a comment, `<!-- ... -->`, or `<!DOCTYPE html>`";
            self.fault(self.tag_at, message.to_string());
            self.skip_tag(text);
            return;
        }
        if self.begun || !self.stack.is_empty() || self.at.part > 0 {
            let message = "`<!DOCTYPE html>` comes first in a literal";
            self.fault(self.tag_at, message.to_string());
        }
        let name = after[8..].split(|&x| x == b'>').next();
        let name = name.unwrap_or_default().trim_ascii();
        if !name.eq_ignore_ascii_case(b"html") {
            let message = "the only doctype is `<!DOCTYPE html>`";
            self.fault(self.tag_at, message.to_string());
        }
        self.begun = true;
        self.at.offset += 8;
        self.state = State::Doctype;
    }

    fn skip_tag(&mut self, text: &str) {
        let after = rest(text, self.at.offset);
        let end = after.iter().position(|&x| x == b'>');
        self.at.offset += end.map_or(after.len(), |x| x + 1);
        self.state = State::Text;
    }

    /// Whether the end tag of the element whose text is being read is here.
    fn closes_raw(&self, text: &str) -> bool {
        let after = rest(text, self.at.offset);
        starts_with(after, "</")
            && starts_with(&after[2..], &self.raw)
            && after
                .get(2 + self.raw.len())
                .is_none_or(|&x| is_space(x) || matches!(x, b'>' | b'/'))
    }

    /// The name of a start tag ends.
    fn named(&mut self) {
        self.begun = true;
        if !is_element(&self.tag) {
            let message = format!(
                "unknown element `<{}>`; a custom element's name has a hyphen",
                self.tag
            );
            self.fault(self.tag_at, message);
        }
        self.spaced = false;
    }

    fn end_start_tag(&mut self, slash: bool) {
        let name = self.tag.clone();
        self.state = State::Text;
        let foreign = self.foreign() || matches!(&*name, "svg" | "math");
        if is_void(&name) && !foreign {
            return;
        }
        if slash {
            if !foreign {
                let message =
                    format!("a `/>` does not close `<{name}>` in HTML; write `</{name}>`");
                self.fault(self.tag_at, message);
            }
            return;
        }
        match &*name {
            "script" | "style" => self.state = State::Raw,
            "title" | "textarea" if !foreign => self.state = State::PlainText,
            _ => {}
        }
        if self.state != State::Text {
            self.raw.clone_from(&name);
        }
        self.stack.push(Open {
            name,
            at: self.tag_at,
            foreign,
        });
    }

    /// An end tag ends.
    fn close(&mut self) {
        self.state = State::Text;
        let name = self.end_tag.clone();
        if is_void(&name) && !self.foreign() {
            let message = format!("`<{name}>` has no end tag: it is a void element");
            self.fault(self.tag_at, message);
            return;
        }
        let Some(top) = self.stack.last() else {
            let message =
                format!("`</{name}>` closes nothing: no `<{name}>` is open in this literal");
            self.fault(self.tag_at, message);
            return;
        };
        if top.name != name {
            let message = format!(
                "`</{name}>` closes `<{}>`, opened at line {}",
                top.name,
                (self.line)(top.at)
            );
            self.fault(self.tag_at, message);
        }
        if let Some(open) = self.stack.iter().rposition(|x| x.name == name) {
            self.stack.truncate(open);
        }
    }

    fn quote_it(&mut self, at: At) {
        let message = format!(
            "quote the attribute's value to put a slot in it: `{}=\"...${{...}}...\"`",
            self.attribute
        );
        self.fault(at, message);
    }

    /// The slot after the part that was read.
    fn slot(&mut self) {
        let at = self.at;
        self.begun = true;
        let name = self.attribute.to_ascii_lowercase();
        let context = match self.state {
            State::Text => Context::Text,
            State::PlainText => Context::PlainText,
            State::BeforeValue => match self.refused(&name) {
                Some(message) => return self.no_slot(at, message),
                None if name == "style" || is_url(&self.tag, &name) => {
                    let message = format!(
                        "quote `{name}`'s value to put a slot in it: `{name}=\"${{...}}\"`"
                    );
                    return self.no_slot(at, message);
                }
                None if !self.spaced => {
                    let message = format!(
                        "a slot cannot name a tag or an attribute: `<{} ${{...}}>`",
                        self.tag
                    );
                    return self.no_slot(at, message);
                }
                None => {
                    self.state = State::AfterOptional;
                    Context::OptionalAttribute(Attribute {
                        name: self.attribute.as_str().into(),
                        starts: self.attribute_at,
                    })
                }
            },
            State::Quoted(_) => {
                let context = match self.refused(&name) {
                    Some(message) => Err(message),
                    None => self.in_quotes(&name),
                };
                self.value.push('\0');
                match context {
                    Ok(context) => context,
                    Err(message) => return self.no_slot(at, message),
                }
            }
            State::Raw => {
                let language = if self.raw == "style" {
                    "CSS"
                } else {
                    "JavaScript"
                };
                let message = format!(
                    "a slot in a `<{}>` element would be {language}; pass the value in a `data-` \
                     attribute",
                    self.raw
                );
                return self.no_slot(at, message);
            }
            State::Comment => {
                let message = "a slot in an HTML comment is not rendered safely";
                return self.no_slot(at, message.to_string());
            }
            State::Bare | State::AfterOptional => return self.quote_it(at),
            State::Doctype => {
                let message = "the only doctype is `<!DOCTYPE html>`";
                return self.no_slot(at, message.to_string());
            }
            _ => {
                let message = "a slot cannot name a tag or an attribute: `<${tag}>`";
                return self.no_slot(at, message.to_string());
            }
        };
        self.slots.push(context);
    }

    fn no_slot(&mut self, at: At, message: String) {
        self.fault(at, message);
    }

    /// Why no value goes into the attribute `name`, when none does.
    fn refused(&self, name: &str) -> Option<String> {
        if name.len() > 2 && name.starts_with("on") {
            return Some(format!(
                "a slot in `{name}` would be JavaScript; pass the value in a `data-` attribute \
                 and read it in a script"
            ));
        }
        (name == "srcset").then(|| {
            "a slot in `srcset` is not supported; build the attribute from `SafeUrl` values"
                .to_string()
        })
    }

    fn in_quotes(&self, name: &str) -> Result<Context, String> {
        if name == "style" {
            return Ok(Context::Css);
        }
        if !is_url(&self.tag, name) {
            return Ok(Context::Attribute);
        }
        let before = self
            .value
            .trim_start_matches(|x: char| x.is_ascii() && is_space(x as u8));
        Ok(match before {
            "" => Context::UrlStart,
            _ if in_host(before) => {
                return Err(format!(
                    "a slot in a URL's scheme or host cannot be escaped: \
                     `{name}=\"https://${{host}}/\"`"
                ))
            }
            _ if before.contains('#') => Context::UrlFragment,
            _ if before.contains('?') => Context::UrlQuery,
            _ => Context::UrlPath,
        })
    }

    fn finish(&mut self) {
        let part = self.parts.len().saturating_sub(1);
        let end = At {
            part,
            offset: self.parts.get(part).map_or(0, String::len),
        };
        match self.state {
            State::Text | State::PlainText | State::Raw => {}
            State::Comment => {
                let message = "a comment is not closed in this literal: end it with `-->`";
                self.fault(end, message.to_string());
            }
            State::Quoted(quote) => {
                let mut message = format!("the value of `{}` is not closed", self.attribute);
                let _ = write!(message, ": end it with `{}`", char::from(quote));
                self.fault(end, message);
            }
            _ => {
                let message = "a tag is not closed in this literal: end it with `>`";
                self.fault(end, message.to_string());
            }
        }
        while let Some(open) = self.stack.pop() {
            let message = format!("`<{}>` is not closed in this literal", open.name);
            self.fault(open.at, message);
        }
    }
}

/// Whether what follows `before` in a URL is still part of its host.
fn in_host(before: &str) -> bool {
    let after = match before.strip_prefix("//") {
        Some(after) => after,
        None => match before.split_once("://") {
            Some((scheme, after)) if is_scheme(scheme) => after,
            _ => return false,
        },
    };
    !after.contains(['/', '?', '#'])
}

fn is_scheme(text: &str) -> bool {
    let rest = |x: u8| x.is_ascii_alphanumeric() || matches!(x, b'+' | b'-' | b'.');
    text.starts_with(|x: char| x.is_ascii_alphabetic()) && text.bytes().all(rest)
}

fn holds(words: &str, word: &str) -> bool {
    words.split_whitespace().any(|x| x == word)
}

fn is_element(name: &str) -> bool {
    name.contains('-') || [HTML, SVG, MATHML].iter().any(|x| holds(x, name))
}

fn is_void(name: &str) -> bool {
    holds(VOID, name)
}

/// Whether the attribute `name` of the element `tag` holds a URL.
fn is_url(tag: &str, name: &str) -> bool {
    let local = name.split_once(':').map_or(name, |x| x.1);
    name.starts_with("xmlns:") || holds(URLS, local) || local == "data" && tag == "object"
}
