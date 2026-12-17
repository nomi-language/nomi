package analysis_test

import (
	"fmt"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/std"
)

// The files of module app, for the rules of short names, directory imports
// and paths at a use (spec §14 *Short names*, *Directory imports*).
var directoryImportFiles = map[string]string{
	"nomi.toml": "[package]\nname = \"app\"\nentry_points = [\"main\"]\n",
	"db/schema.nomi": "pub struct Post\n" +
		"    id: Int\n" +
		"\n" +
		"    pub fn blank() -> Post\n" +
		"        Post{id: 0}\n" +
		"    end\n" +
		"end\n" +
		"\n" +
		"pub enum Kind\n" +
		"    Draft\n" +
		"    Shown(Int)\n" +
		"end\n" +
		"\n" +
		"pub fn post(id: Int) -> Post\n" +
		"    Post{id:}\n" +
		"end\n",
	"db/notifications.nomi":           "pub fn count() -> Int\n    1\nend\n",
	"jobs/notifications.nomi":         "pub struct EmailArgs\n    to: String\nend\n\npub fn count() -> Int\n    2\nend\n",
	"views/admin/users.nomi":          "pub struct UserDetail\n    name: String\nend\n\npub fn render(u: UserDetail) -> String\n    u.name\nend\n",
	"views/admin/reports/daily.nomi":  "pub fn total() -> Int\n    3\nend\n",
	"views/admin/internal/keys.nomi":  "pub fn key() -> Int\n    4\nend\n",
	"pages.nomi":                      "pub fn title() -> String\n    \"pages\"\nend\n",
	"pages/about.nomi":                "pub fn text() -> String\n    \"about\"\nend\n",
	"plugins/billing/nomi.toml":       "[package]\nname = \"billing\"\n",
	"plugins/billing/pay.nomi":        "pub fn amount() -> Int\n    5\nend\n",
	"users.nomi":                      "pub fn count() -> Int\n    6\nend\n",
	"views/admin/reports/weekly.nomi": "pub fn total() -> Int\n    7\nend\n",
	"jobs/admin.nomi":                 "pub fn count() -> Int\n    8\nend\n",
}

// directoryImportErrors is the diagnostics of main.nomi, written as main,
// in module app, each `line:col: message` and its hints after `; `, with
// unused bindings left out.
func directoryImportErrors(t *testing.T, main string) []string {
	t.Helper()
	root := filepath.Join(t.TempDir(), "app")
	for path, text := range directoryImportFiles {
		writeTestFile(t, filepath.Join(root, filepath.FromSlash(path)), text)
	}
	entry := filepath.Join(root, "main.nomi")
	writeTestFile(t, entry, main)
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(main))
	nodes = ast.LowerTypeBodies(nodes)
	lib := std.Load()
	fa, _, _ := analysis.BuildProjectFromEntry(entry, nodes, lib.Primitives, lib.Modules, lib.Files, root, std.MakeLoader())
	var out []string
	for _, e := range append(append([]analysis.TypeError{}, fa.TypeErrors...), analysis.CheckTypes(fa, nodes)...) {
		if e.Code == analysis.UnusedBindingCode {
			continue
		}
		s := fmt.Sprintf("%d:%d: %s", e.Line, e.Col, e.Message)
		if len(e.Hints) > 0 {
			s += "; " + strings.Join(e.Hints, "; ")
		}
		out = append(out, s)
	}
	return out
}

// accepts fails the test when the front end reports anything for main.
func accepts(t *testing.T, main string) {
	t.Helper()
	if got := directoryImportErrors(t, main); len(got) != 0 {
		t.Errorf("the front end rejects it:\n  %s", strings.Join(got, "\n  "))
	}
}

// rejects fails the test when the front end admits main, or reports
// anything but want.
func rejects(t *testing.T, main string, want ...string) {
	t.Helper()
	got := directoryImportErrors(t, main)
	if len(got) == 0 {
		t.Fatal("the front end admits it")
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Errorf("got\n  %s\nwant\n  %s", strings.Join(got, "\n  "), strings.Join(want, "\n  "))
	}
}

// A path below a directory import's name stands wherever a file's short
// name does: a call, a type, a pattern, a struct literal, an owner function,
// a variant. Two files of one short name are told apart through their
// directories, and a deeper path reaches a file below a subdirectory.
func TestDirectoryImport_ReachesFilesInEveryPosition(t *testing.T) {
	accepts(t, `import
    db
    jobs
    views::admin
end

fn kind(k: db::schema.Kind) -> Int
    case k
        db::schema.Kind.Draft -> 0
        db::schema.Kind.Shown(n) -> n
    end
end

fn id(p: db::schema.Post) -> Int
    case p
        db::schema.Post{id:} -> id
    end
end

fn main()
    a: db::schema.Post = db::schema.post(1)
    b = db::schema.Post{id: 2}
    c = db::schema.Post.blank()
    d = kind(db::schema.Kind.Shown(4))
    e = db::notifications.count() + jobs::notifications.count()
    f = jobs::notifications.EmailArgs{to: "x"}
    u: admin::users.UserDetail = admin::users.UserDetail{name: "ada"}
    _ = (id(a), id(b), id(c), d, e, f.to, admin::users.render(u), admin::reports::daily.total())
end
`)
}

// An alias names the directory, and a directory import inside a block binds
// in that block only.
func TestDirectoryImport_AliasAndBlock(t *testing.T) {
	accepts(t, `import views::admin as a

fn main()
    import db

    _ = (a::reports::daily.total(), db::notifications.count())
end
`)
	rejects(t, `fn other() -> Int
    db::notifications.count()
end

fn main()
    import db

    _ = (db::notifications.count(), other())
end
`,
		"2:5: `db::notifications` is not imported; import the file (`import db::notifications`) and write `notifications.count`, or import its directory (`import db`) and keep `db::notifications.count`")
}

// A package's own name alone is its root directory when no file at the root
// has that name, and reaches a root file whose short name a declaration
// takes. The standard library's root is `std`.
func TestDirectoryImport_PackageAndStdRoots(t *testing.T) {
	accepts(t, `import
    app
    std
end

fn users() -> Int
    app::users.count()
end

fn main()
    std::io.print(users())
end
`)
	rejects(t, `import std

fn main()
    _ = std::phrase::format.variant_name(1)
    std::nosuch.f()
end
`,
		"5:5: `std::nosuch` names no file: std has no nosuch.nomi; std holds `std::actors`, `std::add`, `std::angle`, `std::assertions`, `std::averageable`, `std::base64` and more",
		"4:29: `variant_name` is internal to package `std`; `variant_name` is not part of std's public surface")
}

// What `std` holds, for its listing and for did-you-mean, includes the
// modules nested under another (`std::storage::testing`), and leaves out
// the prelude and the modules that declare nothing public (`std::fs::host`).
func TestDirectoryImport_StdHoldsNestedModules(t *testing.T) {
	rejects(t, `import std

fn main()
    std::storage_testing.f()
    std::fs_host.f()
end
`,
		"4:5: `std::storage_testing` names no file: std has no storage_testing.nomi; did you mean `std::storage::testing`?",
		"5:5: `std::fs_host` names no file: std has no fs_host.nomi; std holds `std::actors`, `std::add`, `std::angle`, `std::assertions`, `std::averageable`, `std::base64` and more")

	main := "import std\n\nfn main()\n    std::io.print(1)\nend\n"
	root := filepath.Join(t.TempDir(), "app")
	writeTestFile(t, filepath.Join(root, "nomi.toml"), directoryImportFiles["nomi.toml"])
	entry := filepath.Join(root, "main.nomi")
	writeTestFile(t, entry, main)
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(main))
	nodes = ast.LowerTypeBodies(nodes)
	lib := std.Load()
	fa, _, _ := analysis.BuildProjectFromEntry(entry, nodes, lib.Primitives, lib.Modules, lib.Files, root, std.MakeLoader())
	sym := fa.References[analysis.Pos{Line: 1, Col: 8}]
	if sym == nil || sym.Directory == nil || sym.Directory.Listing == nil {
		t.Fatalf("`import std` binds no directory: %+v", sym)
	}
	held := map[string]bool{}
	for _, f := range sym.Directory.Listing.Files {
		held[f] = true
	}
	for _, want := range []string{"storage", "storage::testing", "http::testing", "fs::testing"} {
		if !held[want] {
			t.Errorf("std's listing lacks %s: %v", want, sym.Directory.Listing.Files)
		}
	}
	for _, not := range []string{"prelude", "fs::host", "phrase::format", "fs/testing", "_fixtures::conn"} {
		if held[not] {
			t.Errorf("std's listing holds %s", not)
		}
	}
}

// Where a file and a directory share a name, the import names the file, and
// a path below the file's name reaches the directory: `.` reaches a member
// of the file, `::` a file in the directory.
func TestDirectoryImport_AFileBesideADirectoryOfItsName(t *testing.T) {
	accepts(t, `import
    app
    pages
end

fn main()
    _ = (pages.title(), pages::about.text(), app::pages::about.text())
end
`)
	rejects(t, `import pages

fn main()
    _ = pages::abut.text()
    _ = pages::about.nosuch()
end
`,
		"4:9: `pages::abut` names no file: pages has no abut.nomi below it; did you mean `pages::about`?",
		"5:22: file 'pages::about' has no member 'nosuch'")
}

// A path below the directory's name that names no file, or names a
// directory, is an error at the use that says what the directory holds.
func TestDirectoryImport_PathsThatReachNoFile(t *testing.T) {
	rejects(t, `import views::admin

fn main()
    _ = admin::user.render(1)
    _ = admin::nosuch.f()
    _ = admin::reports.total()
    _ = admin::reports::monthly.total()
    _ = admin::missing::deep.f()
end
`,
		"4:9: `admin::user` names no file: views::admin has no user.nomi; did you mean `admin::users`?",
		"5:9: `admin::nosuch` names no file: views::admin has no nosuch.nomi; views::admin holds `admin::users`, the directory `admin::internal` and the directory `admin::reports`",
		"6:9: `admin::reports` is a directory, not a file; name a file in it, as in `admin::reports::daily.name`",
		"7:9: `admin::reports::monthly` names no file: views::admin::reports has no monthly.nomi; views::admin::reports holds `admin::reports::daily` and `admin::reports::weekly`",
		"8:9: `admin::missing::deep` names no file: there is no directory views/admin/missing/")
}

// A directory's name is not a value and has no members: a file in it is
// reached with `::`.
func TestDirectoryImport_TheNameIsNotAFile(t *testing.T) {
	rejects(t, `import views::admin

fn main()
    _ = admin.users
    x = admin
    _ = (x, admin::users.render(admin::users.UserDetail{name: ""}))
end
`,
		"4:9: `admin` is a directory, not a file; reach a file in it with `::`, as in `admin::users.name`",
		"5:9: `admin` is a directory, not a value; name a member of a file in it, as in `admin::users.name`")
}

// A directory import through which nothing is reached is unused.
func TestDirectoryImport_UnusedIsAnError(t *testing.T) {
	rejects(t, `import
    db
    views::admin
end

fn main()
    _ = db::notifications.count()
end
`,
		"3:12: imported directory 'admin' is unused — remove the import")
}

// A directory holding a nomi.toml is another module, which no path of this
// module reaches.
func TestDirectoryImport_AnotherPackage(t *testing.T) {
	rejects(t, `import plugins::billing

fn main()
    _ = billing::pay.amount()
end
`,
		"1:8: `plugins::billing` is another package's directory: it holds a nomi.toml; a package is reached by its own name: run `nomi add ./plugins/billing` and import it by that name")
	rejects(t, `import plugins

fn main()
    _ = plugins::billing::pay.amount()
end
`,
		"4:9: `plugins::billing::pay` is in another package's directory: plugins/billing/ holds a nomi.toml")
}

// A local or a parameter named like a directory import's name wins in its
// scope, and a path written there is an error that says so.
func TestDirectoryImport_ALocalShadowsTheName(t *testing.T) {
	rejects(t, `import views::admin

fn show(admin: Int) -> Int
    admin + admin::reports::daily.total()
end

fn main()
    _ = (show(1), admin::reports::daily.total())
end
`,
		"4:13: `admin` here is the parameter on line 3, not the directory views::admin; rename the parameter, or import the directory under another name with `as`")
}

// A file import binds the file's short name and nothing else: the import's
// full path at a use is an error whose hint says what to write.
func TestShortName_AFileImportBindsOnlyItsShortName(t *testing.T) {
	rejects(t, `import
    db::schema
    views
end

fn main()
    _ = (schema.post(1), db::schema.post(2), views::admin::users.render(views::admin::users.UserDetail{name: ""}))
    _ = views::nosuch.f()
end
`,
		"7:26: `db::schema` is not a name in this file: `import db::schema` binds the file as `schema`; write `schema.post`, or import its directory (`import db`) and keep `db::schema.post`",
		"8:9: `views::nosuch` names no file: views has no nosuch.nomi; views holds the directory `views::admin`")
	rejects(t, `import views::admin

fn main()
    _ = views::admin::reports::daily.total()
end
`,
		"4:9: `views::admin::reports::daily` is not a name in this file: `import views::admin` binds the directory as `admin`; write `admin::reports::daily.total`",
		"1:15: imported directory 'admin' is unused — remove the import")
}

// Two imports may not bind one name: the second is an error, whose hint
// says to import the directories or to alias one.
func TestShortName_TwoImportsOfOneNameAreAnError(t *testing.T) {
	rejects(t, `import
    db::notifications
    jobs::notifications
end

fn main()
    _ = notifications.count()
end
`,
		"3:11: 'notifications' is already imported on line 2 from db::notifications; two imports cannot bind one name; import `db` and `jobs` and write `db::notifications` and `jobs::notifications`")
	rejects(t, `import
    views::admin
    jobs::admin
end

fn main()
    _ = admin::users.render(admin::users.UserDetail{name: ""})
end
`,
		"3:11: 'admin' is already imported on line 2 from views::admin; two imports cannot bind one name; import `views` and `jobs` and write `views::admin` and `jobs::admin`")
	accepts(t, `import
    db::notifications
    jobs::notifications as job_notifications
end

fn main()
    _ = notifications.count() + job_notifications.count()
end
`)
}

// Two std modules nested as `testing` under their parents bind one name.
// The hint imports the parents, std modules themselves, and writes the
// paths below their names, and that pair checks. A top-level std module
// keeps its short name: the hint moves the other file of its name.
func TestShortName_TwoNestedStdModulesOfOneName(t *testing.T) {
	rejects(t, `import
    std::fs::testing
    std::process::testing
end

fn main()
    _ = testing.Sandbox{}
end
`,
		"3:19: 'testing' is already imported on line 2 from std::fs::testing; two imports cannot bind one name; import `std::fs` and `std::process` and write `fs::testing` and `process::testing`")
	accepts(t, `import
    std::fs
    std::process
end

fn main()
    _ = fs::testing.run(fs::testing.Sandbox{}, fn -> fs.exists("a"))
    _ = process::testing.run([], fn -> 1)
end
`)
	rejects(t, `import
    std::jobs
    jobs
end

fn main()
    _ = jobs::notifications.count()
end
`,
		"3:5: 'jobs' is already imported on line 2 from std::jobs; two imports cannot bind one name; import `app` in place of `jobs` and write `app::jobs`")
}

// A declaration of the file named like a file import's short name keeps the
// name, and the import is an error whose hint says to import the
// directory or to alias the file.
func TestShortName_ADeclarationTakesTheName(t *testing.T) {
	rejects(t, `import views::admin::users

fn users() -> Int
    1
end

fn main()
    _ = users()
end
`,
		"1:22: 'users' is already defined in this scope as a function on line 3, so `import views::admin::users` cannot bind it; import `views::admin` in place of `views::admin::users` and write `admin::users`")
	rejects(t, `import users

fn users() -> Int
    1
end

fn main()
    _ = users()
end
`,
		"1:8: 'users' is already defined in this scope as a function on line 3, so `import users` cannot bind it; import `app` in place of `users` and write `app::users`")
}

// A local named like a file import's short name wins in its scope; a member
// access on it that fails hints how to reach the file.
func TestShortName_ALocalShadowsTheName(t *testing.T) {
	rejects(t, `import db::schema

fn main()
    schema = 3
    _ = schema.post(1)
end
`,
		"5:16: Int has no field 'post'; `schema` here is the binding on line 4, not the file db::schema; import `db` in place of `db::schema` and write `db::schema.post`")
}

// A path below a std module's name reaches a std module nested in it, as
// `import std::jobs::testing` names it, in every position: a type, a
// pattern, a variant, an owner function and a call. `self` binds the name
// too, and so does an alias.
func TestFilePath_AStdModuleReachesItsNestedModules(t *testing.T) {
	accepts(t, `import
    std::http
    std::jobs
    std::log
end

fn running?(state: jobs::testing.JobState) -> Bool
    case state
        jobs::testing.JobState.Running -> True
        _ -> False
    end
end

fn message(record: log::testing.Record) -> String
    record.message
end

fn main()
    _ = running?(jobs::testing.JobState.Running)
    _ = http::testing.request(http.Method.Get, "/")
    _ = message
    concurrent scope
        _ = jobs::testing.Memory.jobs(jobs::testing.Memory.new(scope))
    end
end
`)
	accepts(t, `import
    std::http as web
    std::jobs.{self, JobStore}
end

fn first<S>(stores: List<S>) -> Option<S> where S: JobStore
    List.first(stores)
end

fn main()
    _ = (jobs::testing.rules(), web::testing.request(web.Method.Get, "/"), first<jobs::testing.Memory>([]))
end
`)
}

// A path below a file's name in a block reaches a file in that block only.
func TestFilePath_InABlock(t *testing.T) {
	accepts(t, `fn main()
    import std::jobs

    _ = jobs::testing.rules()
end
`)
	rejects(t, `fn other() -> List<String>
    jobs::testing.rules()
end

fn main()
    import std::jobs

    _ = (jobs::testing.rules(), other())
end
`,
		"2:5: `jobs::testing` is not imported; import the file (`import jobs::testing`) and write `testing.rules`, or import its directory (`import jobs`) and keep `jobs::testing.rules`")
}

// What `import P::rest` refuses, a path below the name an import of P binds
// refuses in the same words: no file, and a file in another package's
// directory. A std module's plumbing declares nothing public. An import
// that selects names without `self` binds no name to write a path below,
// and neither does a file import of a longer path.
func TestFilePath_WhatAPathBelowAFileRefuses(t *testing.T) {
	rejects(t, `import
    std::http
    std::io
    std::jobs
end

fn main()
    _ = io::nosuch.f()
    _ = jobs::tsting.rules()
    _ = http::host.default_client()
    _ = std::jobs::testing.rules()
end
`,
		"8:9: `io::nosuch` names no file: std::io has no nosuch.nomi below it; no file is below std::io",
		"9:9: `jobs::tsting` names no file: std::jobs has no tsting.nomi below it; did you mean `jobs::testing`?",
		"11:9: `std::jobs::testing` is not a name in this file: `import std::jobs` binds the file as `jobs`; write `jobs::testing.rules`",
		"10:20: `default_client` is internal to package `std`; `default_client` is not part of std's public surface")
	rejects(t, `import std::jobs.JobStore

fn rules<S>(stores: List<S>) -> List<String> where S: JobStore
    jobs::testing.rules()
end

fn main()
end
`,
		"4:5: `jobs::testing` is not imported; import the file (`import jobs::testing`) and write `testing.rules`, or import its directory (`import jobs`) and keep `jobs::testing.rules`")
	rejects(t, `import pages

fn main()
    _ = (pages.title(), pages::nosuch::deep.f())
end
`,
		"4:25: `pages::nosuch::deep` names no file: there is no directory pages/nosuch/")
}

// An import used only through a path below its name is used, as a member
// access that names nothing uses the file it names; one whose own members
// are never named, and below whose name no path is written, is unused.
func TestFilePath_Unused(t *testing.T) {
	accepts(t, `import
    pages
    std::jobs.{self}
end

fn main()
    _ = (pages::about.text(), jobs::testing.rules())
end
`)
	rejects(t, `import
    pages
    std::jobs
end

fn main()
    _ = pages::abut.text()
end
`,
		"7:9: `pages::abut` names no file: pages has no abut.nomi below it; did you mean `pages::about`?",
		"3:10: imported module 'jobs' is unused — remove the import")
}

// An import lists nothing below its name to check a program: not for a
// file whose scope writes no path below its name (std's, a project file
// beside a directory of its name, a package's file of its name), and not
// for a path that reaches its file. Only a path that names no file lists
// what is there, for its message.
func TestFilePath_AnImportListsNothingBelowItsName(t *testing.T) {
	listings := func(main string) (int64, []string) {
		var errs []string
		n := analysis.CountDirectoryListingsForTest(func() { errs = directoryImportErrors(t, main) })
		return n, errs
	}
	for _, main := range []string{`import
    std::io
    std::http.{self, Method}
    views::admin::users
    db::notifications
    pages
end

fn main()
    io.print("${notifications.count()}${pages.title()}")
    _ = users.render(users.UserDetail{name: "a"})
    _ = http.Method.Get
    _ = Method.Get
end
`, `import
    std::jobs
    pages
end

fn main()
    _ = jobs::testing.JobState.Running
    _ = pages::about.text()
end
`} {
		n, errs := listings(main)
		if len(errs) != 0 {
			t.Fatalf("the front end rejects it:\n  %s", strings.Join(errs, "\n  "))
		}
		if n != 0 {
			t.Errorf("checking it listed %d directories, want 0:\n%s", n, main)
		}
	}
	// The counter counts: a path that names no file lists what is below.
	n, errs := listings(`import pages

fn main()
    _ = pages::abut.text()
end
`)
	if len(errs) == 0 {
		t.Fatal("the front end admits a path that names no file")
	}
	if n == 0 {
		t.Errorf("a path that names no file listed nothing; got %v", errs)
	}
}
