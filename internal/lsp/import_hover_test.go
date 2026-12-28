package lsp

import (
	"fmt"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/fileuri"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// importHoverAt writes a package app, whose main.nomi is main with its one
// `▮` taken out, beside two dependencies by dir: play, which has a file of
// its name, and shapes, which has none. It answers the hover at the `▮`.
func importHoverAt(t *testing.T, main string) string {
	t.Helper()
	text, pos := hoverMarkerPosition(t, main)
	files := map[string]string{
		"app/nomi.toml":              "[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\nplay = { dir = \"../play\" }\nshapes = { dir = \"../shapes\" }\n",
		"app/main.nomi":              text,
		"app/users.nomi":             "//# Accounts and what they may do.\n\n/// Someone who signs in.\npub struct User\n    name: String\nend\n\n/// What a user may do.\npub enum Role\n    Reader\n    Writer\nend\n",
		"app/db/posts.nomi":          "//# Posts, read from the database.\n//#\n//# A second paragraph the hover leaves out.\n\n/// The number of posts.\npub fn count() -> Int\n    3\nend\n",
		"app/views/admin/users.nomi": "pub fn count() -> Int\n    1\nend\n",
		"app/views/admin/posts.nomi": "pub fn count() -> Int\n    1\nend\n",
		"play/nomi.toml":             "[package]\nname = \"play\"\n",
		"play/play.nomi":             "//# Pictures and games for children.\n//#\n//# The stage is 400 wide.\n\n/// A circle with its center at 0, 0.\npub fn circle(radius: Int) -> Int\n    radius\nend\n",
		"shapes/nomi.toml":           "[package]\nname = \"shapes\"\n",
		"shapes/circle.nomi":         "pub fn area(r: Int) -> Int\n    r * r * 3\nend\n",
		"shapes/square.nomi":         "pub fn area(s: Int) -> Int\n    s * s\nend\n",
	}
	for i := 1; i <= 10; i++ {
		files[fmt.Sprintf("app/many/f%02d.nomi", i)] = "pub fn one() -> Int\n    1\nend\n"
	}
	dir := writeProject(t, files)
	s := NewServer()
	uri := fileuri.FromPath(filepath.Join(dir, "app", "main.nomi"))
	s.docs.Open(uri, text)
	res, err := ask(s, s.textDocumentHover, &protocol.HoverParams{
		TextDocumentPositionParams: protocol.TextDocumentPositionParams{
			TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)},
			Position:     protocol.Position{Line: uint32(pos.Line - 1), Character: uint32(pos.Col - 1)},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	if res == nil {
		return ""
	}
	return res.Contents.(protocol.MarkupContent).Value
}

const (
	playHover    = "package `play`, from `../play` (nomi.toml)\n\nPictures and games for children."
	postsHover   = "module `db::posts`\n\nPosts, read from the database."
	stdHover     = "package `std`, the standard library\n\nMore in the [reference](https://nomi-lang.org/reference/)"
	userHover    = "```nomi\nstruct User\n    name: String\nend\n```\n\nSomeone who signs in."
	roleHover    = "```nomi\nenum Role\n    Reader\n    Writer\nend\n```\n\nWhat a user may do."
	ioHoverStart = "module `std::io`\n\nInput and output:"
	ioHoverEnd   = "\n\nMore in the [reference](https://nomi-lang.org/reference/io/)"
)

// A name an import binds answers what it is and where it comes from, at
// the import and at a use: a package with its nomi.toml entry and the first
// paragraph of its file's `//#` comment, a module with its path and that
// paragraph, a directory with what it holds, each segment of the path what
// it names, and an alias the name it stands for. A selected item answers
// as its use does.
func TestHover_ImportedNames(t *testing.T) {
	use := "\n\nfn main()\n    _ = play.circle(60)\nend\n"
	cases := []struct{ name, main, want string }{
		{"a package at its import", "import ▮play" + use, playHover},
		{"a package at a use", "import play\n\nfn main()\n    _ = ▮play.circle(60)\nend\n", playHover},
		{"a package's function at a use", "import play\n\nfn main()\n    _ = play.▮circle(60)\nend\n",
			"```nomi\nfn circle(radius: Int) -> Int\n```\n\nA circle with its center at 0, 0."},
		{"a package with no file of its name", "import ▮shapes\n\nfn main()\n    _ = shapes::circle.area(1)\nend\n",
			"package `shapes`, from `../shapes` (nomi.toml)\n\nHolds `circle.nomi` and `square.nomi`."},
		{"a package's name before a path", "import ▮shapes::circle\n\nfn main()\n    _ = circle.area(1)\nend\n",
			"package `shapes`, from `../shapes` (nomi.toml)"},
		{"the package the file is in", "import ▮app\n\nfn main()\n    _ = app::users.User{name: \"a\"}\nend\n",
			"package `app`, the package this file is in\n\nHolds `main.nomi`, `users.nomi`, `db/`, `many/` and `views/`."},
		{"std in a std import", "import ▮std::io\n\nfn main()\n    io.print(\"x\")\nend\n", stdHover},
		{"std alone", "import ▮std\n\nfn main()\n    std::io.print(\"x\")\nend\n", stdHover},
		{"a file of the package at its import", "import db::▮posts\n\nfn main()\n    _ = posts.count()\nend\n", postsHover},
		{"a file of the package at a use", "import db::posts\n\nfn main()\n    _ = ▮posts.count()\nend\n", postsHover},
		{"the directory above a file", "import ▮db::posts\n\nfn main()\n    _ = posts.count()\nend\n", "directory `db`"},
		{"a directory import", "import views::▮admin\n\nfn main()\n    _ = admin::users.count()\nend\n",
			"directory `views::admin`\n\nHolds `posts.nomi` and `users.nomi`."},
		{"the directory above a directory import", "import ▮views::admin\n\nfn main()\n    _ = admin::users.count()\nend\n", "directory `views`"},
		{"a directory of many files", "import ▮many\n\nfn main()\n    _ = many::f01.one()\nend\n",
			"directory `many`\n\nHolds `f01.nomi`, `f02.nomi`, `f03.nomi`, `f04.nomi`, `f05.nomi`, `f06.nomi`, `f07.nomi`, `f08.nomi` and 2 more."},
		{"a selective import's path", "import ▮users.{User, Role}\n\nfn main()\n    _ = User{name: \"a\"}\n    _ = Role.Reader\nend\n",
			"module `users`\n\nAccounts and what they may do."},
		{"a selected type at its import", "import users.{▮User, Role}\n\nfn main()\n    _ = User{name: \"a\"}\n    _ = Role.Reader\nend\n", userHover},
		{"a selected type at a use", "import users.{User, Role}\n\nfn main()\n    _ = ▮User{name: \"a\"}\n    _ = Role.Reader\nend\n", userHover},
		{"a selected enum at its import", "import users.{User, ▮Role}\n\nfn main()\n    _ = User{name: \"a\"}\n    _ = Role.Reader\nend\n", roleHover},
		{"a selected enum at a use", "import users.{User, Role}\n\nfn main()\n    _ = User{name: \"a\"}\n    _ = ▮Role.Reader\nend\n", roleHover},
		{"an alias at its import", "import db::posts as ▮p\n\nfn main()\n    _ = p.count()\nend\n",
			"module `db::posts`, imported as `p`\n\nPosts, read from the database."},
		{"an aliased path", "import db::▮posts as p\n\nfn main()\n    _ = p.count()\nend\n",
			"module `db::posts`, imported as `p`\n\nPosts, read from the database."},
		{"an alias at a use", "import db::posts as p\n\nfn main()\n    _ = ▮p.count()\nend\n",
			"module `db::posts`, imported as `p`\n\nPosts, read from the database."},
		{"an aliased directory", "import views::admin as ▮pages\n\nfn main()\n    _ = pages::users.count()\nend\n",
			"directory `views::admin`, imported as `pages`\n\nHolds `posts.nomi` and `users.nomi`."},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := importHoverAt(t, tc.main); got != tc.want {
				t.Errorf("hover:\n%s\nwant:\n%s", got, tc.want)
			}
		})
	}
}

// Completing an imported file's name shows the hover's first line as the
// item's detail.
func TestHover_AnImportedNamesCompletionDetail(t *testing.T) {
	main := "import db::posts\n\nfn main()\n    _ = pos\nend\n"
	dir := writeProject(t, map[string]string{"db/posts.nomi": "//# Posts.\n\npub fn count() -> Int\n    3\nend\n", "main.nomi": main})
	s := NewServer()
	uri := fileuri.FromPath(filepath.Join(dir, "main.nomi"))
	s.docs.Open(uri, main)
	for _, it := range completeAt(t, s, uri, protocol.Position{Line: 3, Character: 11}) {
		if it.Label != "posts" {
			continue
		}
		if it.Detail == nil || *it.Detail != "module db::posts" {
			t.Errorf("detail of posts = %v, want module db::posts", it.Detail)
		}
		return
	}
	t.Fatal("no completion item posts")
}

// A std module's name answers with its path, the first paragraph of its
// `//#` comment and the link to its reference page, at its import, at a
// use, at `self` and under an alias; a function selected beside `self`
// answers with its declaration at the import and its call at a use.
func TestHover_ImportedStdNames(t *testing.T) {
	cases := []struct{ name, main, start, end string }{
		{"at the import", "import std::▮io\n\nfn main()\n    io.print(\"x\")\nend\n", ioHoverStart, ioHoverEnd},
		{"at a use", "import std::io\n\nfn main()\n    ▮io.print(\"x\")\nend\n", ioHoverStart, ioHoverEnd},
		{"at self", "import std::io.{▮self, print}\n\nfn main()\n    io.print(\"x\")\n    print(\"y\")\nend\n", ioHoverStart,
			"\n\nMore in the [tour](https://nomi-lang.org/modules-and-imports/#import-syntax)"},
		{"under an alias", "import std::io as out\n\nfn main()\n    ▮out.print(\"x\")\nend\n", "module `std::io`, imported as `out`\n\nInput and output:", ioHoverEnd},
		{"a selected function at its import", "import std::io.{self, ▮print}\n\nfn main()\n    io.print(\"x\")\n    print(\"y\")\nend\n",
			"```nomi\nfn print<T>(value: T) -> Unit where T: Display\n```\n\nPrints `value` to standard output", "```"},
		{"a selected function at a use", "import std::io.{self, print}\n\nfn main()\n    io.print(\"x\")\n    ▮print(\"y\")\nend\n",
			"```nomi\nfn print(value: String) -> Unit where String: Display\n```\n\nPrints `value` to standard output", "```"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got := importHoverAt(t, tc.main)
			if !strings.HasPrefix(got, tc.start) || !strings.HasSuffix(got, tc.end) {
				t.Errorf("hover:\n%s\nwant it to start with:\n%s\nand end with:\n%s", got, tc.start, tc.end)
			}
		})
	}
}
