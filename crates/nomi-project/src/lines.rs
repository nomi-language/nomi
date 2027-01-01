//! Which line of a manifest's text writes a key or an entry of a list, for a
//! message to name. Lines count from 1.
//!
//! The text is read line by line and not as TOML, so a line is found in a
//! text that does not parse.

/// The line that writes the key at `path`: a table's header, or the key's in
/// its table. `[effects]` with `self.effects = []` under it writes
/// `effects.self.effects`.
pub fn of_key(text: &str, path: &[&str]) -> Option<u32> {
    let mut header = Vec::new();
    // The first line that writes something in the table that `path` names.
    let mut inside = None;
    for (i, line) in text.split('\n').enumerate() {
        let line = without_comment(line).trim();
        let at = i as u32 + 1;
        let key = if line.starts_with('[') {
            header = parts(line.trim_matches(['[', ']']));
            header.clone()
        } else if let Some((key, _)) = line.split_once('=') {
            [&header[..], &parts(key)].concat()
        } else {
            continue;
        };
        if key == path {
            return Some(at);
        }
        if key.len() > path.len() && key[..path.len()] == *path {
            inside.get_or_insert(at);
        }
    }
    let [table @ .., _] = path else {
        return inside;
    };
    // An inline table's keys are on the line that writes the table.
    inside.or_else(|| {
        let at = of_key(text, table).filter(|_| !table.is_empty())?;
        let line = text.split('\n').nth(at as usize - 1)?;
        let (_, value) = line.split_once('=')?;
        value.trim().starts_with('{').then_some(at)
    })
}

/// The path of the table that the line `at` is in, by the last header above
/// it. None above the first.
pub fn table_at(text: &str, at: u32) -> Option<Vec<String>> {
    let above = text.split('\n').take((at as usize).saturating_sub(1));
    let above = above.map(|x| without_comment(x).trim());
    let last = above.filter(|x| x.starts_with('[')).last();
    last.map(|x| parts(x.trim_matches(['[', ']'])))
}

/// The line that writes `value` in the list at `path`, or else the key's.
pub fn of_entry(text: &str, value: &str, path: &[&str]) -> Option<u32> {
    let start = of_key(text, path)?;
    let quoted = [format!("\"{value}\""), format!("'{value}'")];
    let lines = text.split('\n').enumerate().skip(start as usize - 1);
    for (i, line) in lines {
        let line = without_comment(line).trim();
        let at = i as u32 + 1;
        let header = line.starts_with('[') && !line.starts_with("[\"");
        if at > start && (header || line.contains('=')) {
            break;
        }
        if quoted.iter().any(|x| line.contains(x)) {
            return Some(at);
        }
    }
    Some(start)
}

/// The names of a dotted key, with no quotes.
pub(crate) fn parts(key: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quote = None;
    for c in key.chars() {
        match (c, quote) {
            (_, Some(open)) if c == open => quote = None,
            ('"' | '\'', None) => quote = Some(c),
            ('.', None) => out.push(String::new()),
            (' ' | '\t', None) => {}
            _ => out.last_mut().into_iter().for_each(|x| x.push(c)),
        }
    }
    for part in &mut out {
        *part = part.trim().to_string();
    }
    out
}

/// `line` without a comment that is outside a string.
pub(crate) fn without_comment(line: &str) -> &str {
    let mut quote = None;
    let mut chars = line.char_indices();
    while let Some((at, c)) = chars.next() {
        match (c, quote) {
            ('\\', Some('"')) => _ = chars.next(),
            (_, Some(open)) if c == open => quote = None,
            ('"' | '\'', None) => quote = Some(c),
            ('#', None) => return &line[..at],
            _ => {}
        }
    }
    line
}
