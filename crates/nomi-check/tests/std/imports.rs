//! What an import's path names, by the names that the importing file's
//! package gives packages, and what a path that names no file says.

use std::sync::Arc;

use nomi_check::diagnostic::{Diagnostic, Missing};
use nomi_check::source::{Entry, EntryKind, Folder, Package, Reached, Sources, Stamp};

use crate::{std_sources, Row, Table};

/// The program's directory: `plugins/billing` is another package's root.
struct Tree;

impl Folder for Tree {
    fn entries(&self, path: &str) -> Option<Vec<Entry>> {
        let names: &[&str] = match path {
            "." => &["app.nomi", "views", "plugins", "nomi.toml"],
            "views" => &["admin.nomi", "admin"],
            "views/admin" => &["reports.nomi"],
            "plugins" => &["billing"],
            "plugins/billing" => &["billing.nomi", "nomi.toml"],
            _ => return None,
        };
        let entry = |x: &&str| Entry {
            name: (*x).into(),
            kind: match x.contains('.') {
                true => EntryKind::File,
                false => EntryKind::Directory,
            },
        };
        Some(names.iter().map(entry).collect())
    }

    fn stamp(&self, path: &str) -> Result<Stamp, String> {
        Err(format!("{path}: not read here"))
    }

    fn source(&self, path: &str) -> String {
        path.to_string()
    }
}

/// The program `shop`, whose files are `app` and those of `views`, with the
/// packages `sqlite` and `money`. What `shop` calls `cash` is `money`.
fn shop(app: &str) -> Sources {
    let mut sources = std_sources();
    let view = "pub fn show() -> Int\n    1\nend\n";
    for (package, module, text) in [
        ("", "app", app),
        ("", "views/admin", view),
        ("", "views/admin/reports", view),
        ("sqlite", "sqlite/sqlite", "import jobs\nimport money\n"),
        ("sqlite", "sqlite/jobs", view),
        ("money", "money/rates", view),
    ] {
        let added = sources.add(package, module, text);
        assert!(added.is_ok(), "{module} does not parse");
    }
    let named = |name: &str| Package {
        name: name.into(),
        ..Package::default()
    };
    let own = Package {
        files: Some(Arc::new(Tree)),
        ..named("shop")
    };
    sources.describe("", own);
    sources.describe("sqlite", named("sqlite"));
    sources.describe("money", named("money"));
    let row = |package: &str, name: &str, to: &str, is_file| Row {
        package: package.into(),
        name: name.into(),
        to: to.into(),
        is_file,
    };
    sources.read_imports(Arc::new(Table(vec![
        row("", "shop", "", true),
        row("", "sqlite", "sqlite", true),
        row("", "cash", "money", false),
        row("sqlite", "money", "money", false),
    ])));
    sources
}

#[test]
fn a_path_leads_into_the_package_that_its_first_name_is() {
    let sources = shop("");
    let is_dir = |x| Reached::Directory(x);
    let nothing = |x| Reached::Nothing(x);
    for (from, path, want) in [
        ("app", "views::admin", Ok("views/admin")),
        ("app", "views", Err(is_dir(Missing::Program))),
        ("app", "views::admin::reports", Ok("views/admin/reports")),
        ("app", "views::user", Err(nothing(Missing::Program))),
        // The package's own name.
        ("app", "shop::views::admin", Ok("views/admin")),
        ("app", "shop::app", Ok("app")),
        ("app", "shop::nosuch", Err(nothing(Missing::Own))),
        ("app", "shop", Err(is_dir(Missing::Program))),
        // Another's, which has a file of its name or none.
        ("app", "sqlite", Ok("sqlite/sqlite")),
        ("app", "sqlite::jobs", Ok("sqlite/jobs")),
        ("app", "sqlite::nosuch", Err(nothing(Missing::Dependency))),
        ("app", "cash", Err(is_dir(Missing::Root))),
        ("app", "cash::rates", Ok("money/rates")),
        // The names are the importing package's.
        ("app", "money::rates", Err(nothing(Missing::Program))),
        ("sqlite/sqlite", "jobs", Ok("sqlite/jobs")),
        ("sqlite/sqlite", "money::rates", Ok("money/rates")),
        ("sqlite/sqlite", "views", Err(nothing(Missing::Program))),
        // Another package's root in this one's directory.
        ("app", "plugins", Err(is_dir(Missing::Program))),
        ("app", "plugins::billing", Err(nothing(Missing::Package))),
        ("app", "std", Err(is_dir(Missing::Root))),
        ("app", "std::json", Ok("std/json")),
        ("app", "std::nosuch", Err(nothing(Missing::Std))),
        ("std/json", "io", Ok("std/io")),
        // Std has a module of a package's name.
        ("std/phrase", "money::format", Ok("std/money/format")),
    ] {
        let from = sources.find(from).expect("the file that imports");
        let path: Vec<_> = path.split("::").collect();
        let found = match sources.reach(from, &path) {
            Reached::File(x) => Ok(&*sources[x].module),
            other => Err(other),
        };
        assert_eq!(found, want, "{path:?}");
    }
}

#[test]
fn a_directory_leads_to_its_files_and_is_no_file_itself() {
    let errors = |body: &str| -> Vec<String> {
        let imports = "import views\nimport views::admin\nimport plugins\n";
        let sources = shop(&format!("{imports}\nfn main()\n    _ = {body}\nend\n"));
        let program = nomi_check::check(&sources);
        let file = sources.find("app").expect("the program's file");
        let own = program.diagnostics.iter().filter(|x| x.file == file);
        let errors = own.map(|x| x.problem.message(&program));
        errors.filter(|x| !x.contains("is unused")).collect()
    };
    for (body, want) in [
        ("views::admin.show() + admin::reports.show()", &[][..]),
        ("views", &["`views` is a directory, not a value"]),
        ("views.show()", &["`views` is a directory, not a file"]),
        (
            "views::user.show()",
            &["`views::user` names no file: views has no user.nomi"],
        ),
        (
            "plugins::billing.pay()",
            &["`plugins::billing` is another package's directory: it holds a nomi.toml"],
        ),
        (
            "plugins::billing::pay.now()",
            &[
                "`plugins::billing::pay` is in another package's directory: plugins/billing/ \
               holds a nomi.toml",
            ],
        ),
    ] {
        assert_eq!(errors(body), want, "{body}");
    }
}

#[test]
fn an_unused_directory_is_reported_as_one() {
    let sources = shop("import views\n");
    let program = nomi_check::check(&sources);
    let mut all = program
        .diagnostics
        .iter()
        .map(|x| x.problem.message(&program));
    let want = "imported directory 'views' is unused — remove the import";
    assert!(all.any(|x| x == want));
}

/// The help to change a declaration is for one that the reader can edit.
#[test]
fn a_fetched_package_is_not_for_the_reader_to_edit() {
    let app = "import cash::rates.usual\nimport sqlite::jobs\n\nfn main()\n    \
               _ = usual() + jobs.usual()\nend\n";
    for fetched in [false, true] {
        let mut sources = shop(app);
        for (package, module) in [("money", "money/rates"), ("sqlite", "sqlite/jobs")] {
            let file = sources.find(module).expect("the package's file");
            let internal = "fn usual() -> Int\n    1\nend\n";
            assert!(sources.replace(file, internal).is_ok());
            let of = Package {
                name: package.into(),
                fetched,
                ..Package::default()
            };
            sources.describe(package, of);
        }
        let program = nomi_check::check(&sources);
        let unseen = |x: &&Diagnostic| x.problem.code() == "internal-declaration";
        let found: Vec<_> = program.diagnostics.iter().filter(unseen).collect();
        assert_eq!(found.len(), 2);
        for x in found {
            let want: &[&str] = match fetched {
                true => &[],
                false => &["write `pub` on its declaration to name it from another package"],
            };
            assert_eq!(x.hints(&program), want);
        }
    }
}
