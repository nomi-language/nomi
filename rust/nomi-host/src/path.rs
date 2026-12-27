//! std's `path/host`: Go's `path`, whose paths have slashes on every system
//! (rt/path.go).

/// The shortest path to the same place, without looking at a file system.
pub(crate) fn clean(path: &str) -> String {
    let rooted = path.starts_with('/');
    let mut kept: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if kept.last().is_some_and(|&last| last != "..") => drop(kept.pop()),
            // Nothing is above the root.
            ".." if rooted => {}
            _ => kept.push(part),
        }
    }
    let joined = kept.join("/");
    match (rooted, &joined[..]) {
        (true, _) => format!("/{joined}"),
        (false, "") => ".".into(),
        (false, _) => joined,
    }
}

/// The parts that are not empty, joined and cleaned.
pub(crate) fn join(parts: Vec<&str>) -> String {
    let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    if parts.is_empty() {
        return String::new();
    }
    clean(&parts.join("/"))
}

/// The last part of the cleaned path.
pub(crate) fn base(path: &str) -> String {
    let path = clean(path);
    match path.rsplit('/').next() {
        Some("") | None => "/".into(),
        Some(last) => last.into(),
    }
}

/// What is before the last slash, cleaned.
pub(crate) fn dir(path: &str) -> String {
    clean(path.rfind('/').map_or("", |at| &path[..=at]))
}
