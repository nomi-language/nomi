//! Text as Markdown and HTML hold it.

/// `text` with the marks of HTML written as entities.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\'' => out.push_str("&#39;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&#34;"),
            c => out.push(c),
        }
    }
    out
}

/// Whether each line of `text` is in a fenced block of code, its fences
/// among them, for a text whose fences start their lines.
pub fn lines_with_fences(text: &str) -> impl Iterator<Item = (&str, bool)> {
    let mut is_open = false;
    text.split('\n').map(move |line| {
        let is_fence = line.starts_with("```");
        is_open ^= is_fence;
        (line, is_open || is_fence)
    })
}
