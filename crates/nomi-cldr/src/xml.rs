//! The part of XML that CLDR's collation files are written in.

/// An element, with what is read of it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Element>,
    /// Its text, without that of the elements in it.
    pub text: String,
}

impl Element {
    /// The elements in this one that have a name.
    pub fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// The value of an attribute, "" when it has none of the name.
    pub fn attribute(&self, name: &str) -> &str {
        let mut all = self.attributes.iter();
        all.find(|(of, _)| of == name)
            .map_or("", |(_, value)| value)
    }
}

/// Reads a document's element.
pub(crate) fn read(document: &str) -> Result<Element, String> {
    // The elements that are open, below one that stands for the document.
    let mut open = vec![Element::default()];
    let mut rest = document;
    loop {
        let (text, markup) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
        let last = open
            .last_mut()
            .ok_or("an element ends that did not start")?;
        last.text += &unescaped(text)?;
        if markup.is_empty() {
            break;
        }
        let until = |start: &str, end: &str| {
            let after = markup.strip_prefix(start)?;
            Some(after.split_once(end).ok_or(format!("`{start}` has no end")))
        };
        if let Some(cdata) = until("<![CDATA[", "]]>") {
            let (text, after) = cdata?;
            last.text += text;
            rest = after;
        } else if let Some(skipped) = until("<!--", "-->").or_else(|| until("<?", "?>")) {
            rest = skipped?.1;
        } else if let Some(skipped) = until("<!", ">") {
            // A document type, with no declarations in it.
            rest = skipped?.1;
        } else if let Some(tag) = until("</", ">") {
            let (name, after) = tag?;
            let ended = open.pop().unwrap_or_default();
            if ended.name != name.trim() {
                return Err(format!("`{}` ends as `{name}`", ended.name));
            }
            let last = open
                .last_mut()
                .ok_or("an element ends that did not start")?;
            last.children.push(ended);
            rest = after;
        } else {
            let (element, is_empty, after) = start(markup)?;
            match is_empty {
                true => last.children.push(element),
                false => open.push(element),
            }
            rest = after;
        }
    }
    match (open.pop(), open.is_empty()) {
        (Some(document), true) => {
            let mut children = document.children.into_iter();
            children.next().ok_or("it has no element".to_string())
        }
        (last, _) => Err(format!("`{}` has no end", last.unwrap_or_default().name)),
    }
}

/// Reads `<name a="b">`, whether it is an element by itself, and what follows.
fn start(markup: &str) -> Result<(Element, bool, &str), String> {
    let bad = || {
        let line = markup.lines().next().unwrap_or("");
        format!("bad element `{line}`")
    };
    let is_end = |c: char| c.is_whitespace() || matches!(c, '/' | '>' | '=');
    let name = |text: &'_ str| text.find(is_end).filter(|end| *end > 0);
    let mut rest = &markup[1..];
    let end = name(rest).ok_or_else(bad)?;
    let mut element = Element {
        name: rest[..end].to_string(),
        ..Element::default()
    };
    rest = &rest[end..];
    loop {
        rest = rest.trim_start();
        for (close, is_empty) in [("/>", true), (">", false)] {
            if let Some(after) = rest.strip_prefix(close) {
                return Ok((element, is_empty, after));
            }
        }
        let end = name(rest).ok_or_else(bad)?;
        let (attribute, after) = rest.split_at(end);
        let value = after.trim_start().strip_prefix('=').ok_or_else(bad)?;
        let value = value.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
        let quote = quote.ok_or_else(bad)?;
        let (value, after) = value[1..].split_once(quote).ok_or_else(bad)?;
        let attribute = (attribute.to_string(), unescaped(value)?);
        element.attributes.push(attribute);
        rest = after;
    }
}

/// Text with each `&amp;` and `&#x26;` as the character it stands for.
fn unescaped(text: &str) -> Result<String, String> {
    let mut parts = text.split('&');
    let mut out = parts.next().unwrap_or("").to_string();
    for part in parts {
        let bad = || format!("bad reference `&{}`", part.lines().next().unwrap_or(""));
        let (name, after) = part.split_once(';').ok_or_else(bad)?;
        let number = |digits: &str, radix| u32::from_str_radix(digits, radix).ok();
        let c = match (name, name.strip_prefix("#x"), name.strip_prefix('#')) {
            ("amp", ..) => Some('&'),
            ("lt", ..) => Some('<'),
            ("gt", ..) => Some('>'),
            ("quot", ..) => Some('"'),
            ("apos", ..) => Some('\''),
            (_, Some(digits), _) => number(digits, 16).and_then(char::from_u32),
            (_, _, Some(digits)) => number(digits, 10).and_then(char::from_u32),
            _ => None,
        };
        out.push(c.ok_or_else(bad)?);
        out += after;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_reads_as_its_elements() {
        let document = "<?xml version=\"1.0\"?>\n<!DOCTYPE ldml SYSTEM \"a.dtd\">\n<!-- a < b -->\n\
                        <ldml>a &amp; <b type = 'x&#x3c;' alt=\"\">1<![CDATA[&a < b]]>2<c/></b>d</ldml>\n";
        let read = read(document).expect("a document");
        assert_eq!((read.name.as_str(), read.text.as_str()), ("ldml", "a & d"));
        let b = read.named("b").next().expect("a child");
        assert_eq!(b.text, "1&a < b2");
        assert_eq!((b.attribute("type"), b.attribute("other")), ("x<", ""));
        assert_eq!(b.named("c").count(), 1);
    }

    #[test]
    fn text_that_is_no_document_says_why() {
        for (text, why) in [
            ("", "it has no element"),
            ("<a>", "`a` has no end"),
            ("<a></b>", "`a` ends as `b`"),
            ("</a>", "`` ends as `a`"),
            ("<a b>", "bad element `<a b>`"),
            ("<a>&b;</a>", "bad reference `&b;`"),
            ("<a><!-- </a>", "`<!--` has no end"),
        ] {
            assert_eq!(read(text), Err(why.to_string()), "{text}");
        }
    }
}
