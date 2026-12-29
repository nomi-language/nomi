//! The keys that a manifest may hold and what each is, and a manifest's text
//! held to them.
//!
//! A key that no table here has is a problem at its line, so a misspelled one
//! is never read as nothing. A table named for the package or for one of its
//! dependencies is that package's tools' own, and is not looked at.

use std::path::Path;

use nomi_text::quote::quote;
use nomi_text::suggest::closest;
use toml::de::{DeTable, DeValue};
use toml::Spanned;

use crate::lines;
use crate::problem::Problem;

pub(crate) enum Shape {
    Text,
    Flag,
    Texts,
    Table(Table),
    /// A table whose keys are free, with what each value is.
    Entries(&'static Shape),
}

pub(crate) struct Table {
    /// What a message calls the value that should be the table.
    name: &'static str,
    keys: &'static [(&'static str, Shape)],
    /// What the keys hold, where the name closest to a wrong one is often not
    /// the one that was meant.
    about: &'static str,
}

/// What a kind of file holds.
pub(crate) struct Schema {
    file: &'static str,
    table: Table,
}

impl Schema {
    /// The keys outside every table, and the tables.
    pub fn keys(&self) -> impl Iterator<Item = &'static str> {
        self.table.keys.iter().map(|x| x.0)
    }
}

const fn table(name: &'static str, keys: &'static [(&'static str, Shape)]) -> Table {
    let about = "";
    Table { name, keys, about }
}

pub(crate) static WORKSPACE: Schema = Schema {
    file: crate::workspace::FILE,
    table: table("", &[("members", Shape::Texts), ("exclude", Shape::Texts)]),
};

/// What an edit of a package's dependencies reads. A problem in the rest of
/// the file, or a table of a dependency that is not there yet, is not in the
/// way of the edit.
pub(crate) static DEPENDENCIES: Schema = Schema {
    file: crate::manifest::FILE,
    table: table(
        "",
        &[
            (
                "package",
                Shape::Table(table(
                    "struct { Name string \"toml:\\\"name\\\"\"; Nomi string \"toml:\\\"nomi\\\"\" }",
                    &[("name", Shape::Text), ("nomi", Shape::Text)],
                )),
            ),
            ("dependencies", ENTRIES),
        ],
    ),
};

const ENTRIES: Shape = Shape::Entries(&Shape::Table(table(
    "pkgcache.DependencyEntry",
    &[
        ("repo", Shape::Text),
        ("subdir", Shape::Text),
        ("version", Shape::Text),
        ("commit", Shape::Text),
        ("dir", Shape::Text),
        ("effects", Shape::Texts),
        ("effects_in_tests", Shape::Texts),
    ],
)));

pub(crate) static PACKAGE: Schema = Schema {
    file: crate::manifest::FILE,
    table: table(
        "",
        &[
            (
                "package",
                Shape::Table(table(
                    "[package]",
                    &[
                        ("name", Shape::Text),
                        ("nomi", Shape::Text),
                        ("entry_points", Shape::Texts),
                    ],
                )),
            ),
            ("dependencies", ENTRIES),
            (
                "i18n",
                Shape::Table(table(
                    "[i18n]",
                    &[
                        ("locales", Shape::Texts),
                        ("source_locale", Shape::Text),
                        ("partial_locales", Shape::Texts),
                        ("catalogs", Shape::Text),
                        ("web_embedded", Shape::Texts),
                    ],
                )),
            ),
            (
                "money",
                Shape::Table(table("[money]", &[("custom_currencies", Shape::Texts)])),
            ),
            (
                "effects",
                Shape::Table(Table {
                    name: "[effects]",
                    keys: &[
                        (
                            "self",
                            Shape::Table(Table {
                                name: "analysis.selfTable",
                                keys: &[
                                    ("entries_required", Shape::Flag),
                                    ("effects", Shape::Texts),
                                    ("effects_in_tests", Shape::Texts),
                                    ("modules", Shape::Entries(&Shape::Texts)),
                                ],
                                about: "`effects` lists the effects this package's own code may have, by std module, and `effects_in_tests` those its tests may also have, `entries_required` makes every module of the project have an entry, and [effects.self.modules] holds an entry for each of its modules",
                            }),
                        ),
                        (
                            "dependencies",
                            Shape::Table(Table {
                                name: "analysis.dependenciesTable",
                                keys: &[
                                    ("entries_required", Shape::Flag),
                                    ("effects", Shape::Texts),
                                    ("effects_in_tests", Shape::Texts),
                                ],
                                about: "`effects` and `effects_in_tests` list the most effects any dependency may have, and `entries_required` makes every [dependencies] entry have an `effects` key; a dependency's own allowance is the `effects` key of its [dependencies] entry",
                            }),
                        ),
                    ],
                    about: "it holds two tables: [effects.self] is the effects this package's own code may have, and [effects.dependencies] the effects the code of the packages it depends on may have",
                }),
            ),
        ],
    ),
};

/// A manifest's text that parses, with each value of the type its key takes.
pub(crate) struct Document<'t> {
    path: &'t Path,
    text: &'t str,
    root: DeTable<'t>,
    schema: &'static Schema,
    unknown: Vec<Unknown>,
}

/// A key that the table at `path` does not have.
struct Unknown {
    starts: usize,
    table: &'static Table,
    path: Vec<String>,
    key: String,
    is_table: bool,
    /// Whether the text writes only what is below it, as `key.more = 1` does.
    is_implicit: bool,
}

impl<'t> Document<'t> {
    pub fn read(
        path: &'t Path,
        text: &'t str,
        schema: &'static Schema,
    ) -> Result<Document<'t>, Problem> {
        let refused = |line: Option<u32>, message| Problem::Manifest {
            path: path.to_path_buf(),
            line,
            message,
        };
        let root = DeTable::parse(text).map_err(|why| {
            let line = line_at(text, why.span().map_or(0, |x| x.start));
            refused(Some(line), format!("toml: line {line}: {}", why.message()))
        })?;
        let mut out = Document {
            path,
            text,
            root: root.into_inner(),
            schema,
            unknown: Vec::new(),
        };
        let read = Walk {
            text,
            path: Vec::new(),
            unknown: &mut out.unknown,
        };
        let read = { read }.table(&out.root, &schema.table);
        read.map_err(|message| refused(None, message))?;
        out.unknown.sort_by_key(|x| x.starts);
        Ok(out)
    }

    /// The value at `path`.
    fn find(&self, path: &[&str]) -> Option<&DeValue<'t>> {
        let (last, above) = path.split_last()?;
        let table = match above {
            [] => &self.root,
            _ => self.find(above)?.as_table()?,
        };
        // The Go decoder takes a key in another case too.
        let is = |of: fn(&str, &str) -> bool| table.iter().find(|x| of(x.0.get_ref(), last));
        let found = is(|x, y| x == y).or_else(|| is(str::eq_ignore_ascii_case));
        found.map(|x| x.1.get_ref())
    }

    pub fn has(&self, path: &[&str]) -> bool {
        self.find(path).is_some()
    }

    pub fn has_table(&self, path: &[&str]) -> bool {
        self.find(path).is_some_and(DeValue::is_table)
    }

    pub fn text(&self, path: &[&str]) -> Option<String> {
        self.find(path)?.as_str().map(String::from)
    }

    pub fn flag(&self, path: &[&str]) -> bool {
        self.find(path).and_then(DeValue::as_bool) == Some(true)
    }

    pub fn texts(&self, path: &[&str]) -> Option<Vec<String>> {
        let list = self.find(path)?.as_array()?;
        let texts = list.iter().filter_map(|x| x.get_ref().as_str());
        Some(texts.map(String::from).collect())
    }

    /// The keys of the table at `path`, in order.
    pub fn keys(&self, path: &[&str]) -> Vec<String> {
        let table = self.find(path).and_then(DeValue::as_table);
        let keys = table.into_iter().flat_map(|x| x.keys());
        let mut keys: Vec<_> = keys.map(|x| x.get_ref().to_string()).collect();
        keys.sort();
        keys
    }

    /// A problem at the line that writes the key at `path`.
    pub fn at(&self, path: &[&str], message: String) -> Problem {
        self.problem(lines::of_key(self.text, path), message)
    }

    /// A problem at the line that writes `value` in the list at `path`.
    pub fn at_entry(&self, path: &[&str], value: &str, message: String) -> Problem {
        let line = match value {
            "" => lines::of_key(self.text, path),
            _ => lines::of_entry(self.text, value, path),
        };
        self.problem(line, message)
    }

    fn problem(&self, line: Option<u32>, message: String) -> Problem {
        let path = self.path.to_path_buf();
        Problem::Manifest {
            path,
            line,
            message,
        }
    }

    /// Refuses the first key that no table has and that is not one of
    /// `tools`, the names of the packages whose tools may have a table.
    pub fn refuse_unknown(&self, tools: &[String]) -> Result<(), Problem> {
        let is_tools = |x: &Unknown| x.path.is_empty() && tools.contains(&x.key);
        let Some(unknown) = self.unknown.iter().find(|x| !is_tools(x)) else {
            return Ok(());
        };
        let path = unknown.path.iter().chain([&unknown.key]);
        let path: Vec<&str> = path.map(String::as_str).collect();
        let message = match unknown.path.is_empty() {
            true => self.outside_tables(unknown, tools),
            false => unknown.message(),
        };
        Err(self.at(&path, message))
    }

    /// What to say of a key or a table that the file does not have.
    fn outside_tables(&self, unknown: &Unknown, tools: &[String]) -> String {
        let (file, key) = (self.schema.file, &unknown.key);
        let all = self.schema.table.keys;
        let is_table = |x: &Shape| matches!(x, Shape::Table(_) | Shape::Entries(_));
        let keys = all.iter().filter(|x| !is_table(&x.1)).map(|x| x.0);
        let keys: Vec<_> = keys.collect();
        let tables = all.iter().filter(|x| is_table(&x.1)).map(|x| x.0);
        let mut tables: Vec<_> = tables.collect();
        tables.sort_unstable();
        let brackets = |x: &[&str]| x.iter().map(|x| format!("[{x}]")).collect::<Vec<_>>();
        let listed = brackets(&tables).join(", ");
        if !unknown.is_table && !unknown.is_implicit {
            return match closest(key, keys.iter().copied()) {
                _ if keys.is_empty() => format!(
                    "{file} has no top-level key `{key}`; every key is in a table ({listed})"
                ),
                Some(near) => format!("{file} has no key `{key}`; did you mean `{near}`?"),
                None if tables.is_empty() => format!(
                    "{file} has no key `{key}`; its keys are {}",
                    in_ticks(&keys)
                ),
                None => format!(
                    "{file} has no key `{key}`; its keys are {}, and its tables {listed}",
                    in_ticks(&keys)
                ),
            };
        }
        if let Some(near) = closest(key, tables.iter().copied()) {
            return format!("{file} has no [{key}] table; did you mean [{near}]?");
        }
        if tables.is_empty() {
            let keys = in_ticks(&keys);
            return format!("{file} has no [{key}] table; it has no tables, only the keys {keys}");
        }
        let mut tools: Vec<&str> = tools.iter().map(String::as_str).collect();
        tools.sort_unstable();
        tools.dedup();
        let tools = match &brackets(&tools)[..] {
            [] => ", each named for the package or a dependency".to_string(),
            [one] => format!(" {one}"),
            [more @ .., last] => format!(" {} and {last}", more.join(", ")),
        };
        format!(
            "{file} has no [{key}] table; its tables are {listed}, and its tools' tables{tools}"
        )
    }
}

impl Unknown {
    fn message(&self) -> String {
        let (path, key) = (self.path.join("."), &self.key);
        let keys: Vec<_> = self.table.keys.iter().map(|x| x.0).collect();
        let near = closest(key, keys.iter().copied()).filter(|_| !self.is_implicit);
        match (self.table.about, near) {
            ("", Some(near)) => format!("[{path}] has no key `{key}`; did you mean `{near}`?"),
            ("", None) => format!(
                "[{path}] has no key `{key}`; its keys are {}",
                in_ticks(&keys)
            ),
            (about, _) => format!("[{path}] has no key `{key}`; {about}"),
        }
    }
}

fn in_ticks(keys: &[&str]) -> String {
    let keys: Vec<_> = keys.iter().map(|x| format!("`{x}`")).collect();
    keys.join(", ")
}

/// Holds each value to its shape, and finds the keys that no table has.
struct Walk<'w> {
    text: &'w str,
    path: Vec<String>,
    unknown: &'w mut Vec<Unknown>,
}

impl Walk<'_> {
    fn table(&mut self, of: &DeTable, table: &'static Table) -> Result<(), String> {
        for (key, value) in of {
            let name = key.get_ref();
            let is = |of: fn(&str, &str) -> bool| table.keys.iter().find(|x| of(x.0, name));
            let known = is(|x, y| x == y).or_else(|| is(str::eq_ignore_ascii_case));
            let Some((_, shape)) = known else {
                self.unknown.push(Unknown {
                    starts: key.span().start,
                    table,
                    path: self.path.clone(),
                    key: name.to_string(),
                    is_table: value.get_ref().is_table(),
                    is_implicit: value.get_ref().is_table() && value.span() == key.span(),
                });
                continue;
            };
            self.path.push(name.to_string());
            self.value(value, shape)?;
            self.path.pop();
        }
        Ok(())
    }

    fn value(&mut self, value: &Spanned<DeValue>, shape: &'static Shape) -> Result<(), String> {
        let expected = match (shape, value.get_ref()) {
            (Shape::Text, DeValue::String(_)) | (Shape::Flag, DeValue::Boolean(_)) => return Ok(()),
            (Shape::Table(table), DeValue::Table(of)) => return self.table(of, table),
            (Shape::Entries(shape), DeValue::Table(of)) => {
                for (key, value) in of {
                    self.path.push(key.get_ref().to_string());
                    self.value(value, shape)?;
                    self.path.pop();
                }
                return Ok(());
            }
            // The Go decoder reads a map that is no table as an empty one
            // (rust/go-defects.md).
            (Shape::Entries(_), _) => return Ok(()),
            (Shape::Texts, DeValue::Array(list)) => {
                let other = list.iter().find(|x| !x.get_ref().is_str());
                match other {
                    Some(other) => return Err(self.mismatch(value, other.get_ref(), "string")),
                    None => return Ok(()),
                }
            }
            (Shape::Text, _) => "string",
            (Shape::Flag, _) => "boolean",
            (Shape::Texts, _) => "slice",
            (Shape::Table(table), other) => {
                let (at, found) = (self.place(value), go_type(other));
                let name = table.name;
                return Err(format!(
                    "{at}type mismatch for {name}: expected table but found {found}"
                ));
            }
        };
        Err(self.mismatch(value, value.get_ref(), expected))
    }

    fn mismatch(&self, at: &Spanned<DeValue>, found: &DeValue, expected: &str) -> String {
        let (at, found) = (self.place(at), go_type(found));
        format!(
            "{at}incompatible types: TOML value has type {found}; destination has type {expected}"
        )
    }

    fn place(&self, value: &Spanned<DeValue>) -> String {
        let line = line_at(self.text, value.span().start);
        let is_bare = |x: &str| {
            let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
            !x.is_empty() && x.bytes().all(plain)
        };
        let names = self.path.iter().map(|x| match is_bare(x) {
            true => x.clone(),
            false => format!("\"{}\"", x.replace('\\', "\\\\").replace('"', "\\\"")),
        });
        let names = names.collect::<Vec<_>>().join(".");
        format!("toml: line {line} (last key {}): ", quote(names.as_bytes()))
    }
}

/// What the Go decoder calls the type of a value.
fn go_type(of: &DeValue) -> &'static str {
    match of {
        DeValue::String(_) => "string",
        DeValue::Integer(_) => "int64",
        DeValue::Float(_) => "float64",
        DeValue::Boolean(_) => "bool",
        DeValue::Datetime(_) => "time.Time",
        DeValue::Array(_) => "[]any",
        DeValue::Table(_) => "map[string]any",
    }
}

fn line_at(text: &str, offset: usize) -> u32 {
    let before = text.as_bytes().iter().take(offset);
    before.filter(|&&x| x == b'\n').count() as u32 + 1
}
