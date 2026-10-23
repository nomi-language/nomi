package vmhost

import (
	"bytes"
	"context"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"
	"time"
)

// fixtureExtensions is the fixture: module constkit declares the
// `const_table` extension, written against std/extension alone, and module
// rates uses it.
const fixtureExtensions = "../testdata/extensions"

// copyFixture copies the fixture's modules into a fresh directory and
// answers it, so a test may edit them.
func copyFixture(t *testing.T) string {
	t.Helper()
	dir := t.TempDir()
	err := filepath.WalkDir(fixtureExtensions, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(fixtureExtensions, path)
		target := filepath.Join(dir, rel)
		if d.IsDir() {
			return os.MkdirAll(target, 0o755)
		}
		data, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		return os.WriteFile(target, data, 0o644)
	})
	if err != nil {
		t.Fatal(err)
	}
	return dir
}

func writeFile(t *testing.T, path, text string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
}

// extensionModules writes a module `ext` whose ext.nomi is extSrc, and a
// module `app` that requires it, holding files; it answers app's root.
func extensionModules(t *testing.T, extSrc string, files map[string]string) string {
	t.Helper()
	dir := t.TempDir()
	writeFile(t, filepath.Join(dir, "ext", "nomi.toml"), "[module]\nname = \"ext\"\n")
	writeFile(t, filepath.Join(dir, "ext", "go.mod"), "module ext\n\ngo 1.27.0\n")
	writeFile(t, filepath.Join(dir, "ext", "ext.nomi"), extSrc)
	app := filepath.Join(dir, "app")
	writeFile(t, filepath.Join(app, "nomi.toml"), "[module]\nname = \"app\"\nentry_points = [\"main\"]\n")
	writeFile(t, filepath.Join(app, "go.mod"), "module app\n\ngo 1.27.0\n\nrequire ext v0.0.0\n\nreplace ext => ../ext\n")
	for name, text := range files {
		writeFile(t, filepath.Join(app, name), text)
	}
	return app
}

// genExtension is an extension `gen` whose expand is body, with helpers
// after it. It imports what body and helpers name, and discards the
// parameters body does not read.
func genExtension(body, helpers string) string {
	uses := body + helpers
	names := []string{"Declaration", "Expansion", "Extension", "Input", "Request", "Site"}
	if strings.Contains(uses, "Source") {
		names = append(names, "Source")
	}
	imports := "    std/extension.{" + strings.Join(names, ", ") + "}\n"
	if strings.Contains(uses, "io.") {
		imports += "    std/io\n"
	}
	discards := ""
	for _, p := range []string{"decl", "inputs", "sites"} {
		if !strings.Contains(body, p) {
			discards += "        _ = " + p + "\n"
		}
	}
	return "import {\n" + imports + `    std/json.Json
}

pub extension gen: Gen

type Gen

impl Extension for Gen {
    fn request(decl: Declaration, config: Json) -> Request {
        _ = decl
        _ = config
        #Request{files: [], sites: ["gen"]}
    }

    fn expand(decl: Declaration, config: Json, inputs: List<Input>, sites: List<Site>) -> Expansion {
        _ = config
` + discards + body + `
    }
}
` + helpers
}

const genMain = "import {\n    ext.gen\n    std/io\n}\n\ngen! answer\n\nfn main() {\n    io.print(answer())\n}\n"

// extensionLoadOrderProgram is a module `app` that uses an extension of
// module `ext`, beside it: the load-order test's case of a program whose
// front end builds and runs another program (TestLoadOrderDoesNotChangeAProgram).
const extensionLoadOrderProgram = `// FILE: main.nomi
import {
    ext.gen
    std/io
}

gen! answer ` + "`41`" + `

fn main() {
    io.print(answer() + 1)
}
// FILE: nomi.toml
[module]
name = "app"
entry_points = ["main"]
// FILE: go.mod
module app

go 1.27.0

require ext v0.0.0

replace ext => ./ext
// FILE: ext/nomi.toml
[module]
name = "ext"
// FILE: ext/go.mod
module ext

go 1.27.0
// FILE: ext/ext.nomi
import {
    std/extension.{Declaration, Expansion, Extension, Input, Request, Site, Source}
    std/json.Json
}

pub extension gen: Gen

type Gen

impl Extension for Gen {
    fn request(decl: Declaration, config: Json) -> Request {
        _ = decl
        _ = config
        #Request{files: [], sites: []}
    }

    fn expand(decl: Declaration, config: Json, inputs: List<Input>, sites: List<Site>) -> Expansion {
        _ = config
        _ = inputs
        _ = sites
        case decl.body {
            Some(body) ->
                Source.new()
                |> Source.add("fn ${decl.name}() -> Int {\n    ")
                |> Source.mapped(body.text, body.span)
                |> Source.add("\n}\n")
                |> Source.expansion()

            None -> Declaration.error(decl, "no value")
        }
    }
}
`

// The load-order test's extension program runs: its expansion is the
// function the program calls, with the body's text as its value.
func TestExtension_LoadOrderProgramRuns(t *testing.T) {
	entry, err := writeInput(t.TempDir(), extensionLoadOrderProgram)
	if err != nil {
		t.Fatal(err)
	}
	if got := runText(t, entry); got != "42\n" {
		t.Errorf("got %q, want 42", got)
	}
}

// checkText is the text of what checking the program at path reports, or
// "" when it checks.
func checkText(t *testing.T, path string) string {
	t.Helper()
	err := Check(path)
	if err == nil {
		return ""
	}
	return err.Error()
}

func runText(t *testing.T, path string) string {
	t.Helper()
	var out bytes.Buffer
	p, err := Load(path, WithOutput(&out))
	if err != nil {
		t.Fatalf("load %s: %v", path, err)
	}
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run %s: %v", path, err)
	}
	return out.String()
}

// The fixture's tables expand to lookup functions, which run.
func TestExtension_FixtureRuns(t *testing.T) {
	got := runText(t, filepath.Join(fixtureExtensions, "rates", "main.nomi"))
	want := "9200\nPound \"sterling\"\nYen ${not interpolated}\nFalse\n"
	if got != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
	if text := checkText(t, filepath.Join(fixtureExtensions, "constkit", "constkit.nomi")); text != "" {
		t.Errorf("the extension module does not check: %s", text)
	}
}

// What `nomi expand` prints: the source the extension wrote.
func TestExtension_Expansions(t *testing.T) {
	exps, err := Expansions(filepath.Join(fixtureExtensions, "rates", "tables.nomi"))
	if err != nil {
		t.Fatal(err)
	}
	if len(exps) != 2 || exps[0].Name != "rate" || exps[1].Name != "currency_name" || exps[0].Extension != "const_table" || exps[0].Module != "constkit" {
		t.Fatalf("got %+v", exps)
	}
	if !strings.Contains(exps[0].Source, "pub fn rate(code: String) -> Maybe<Int> {") || !strings.Contains(exps[0].Source, `"usd" -> Some(9200)`) {
		t.Errorf("rate expands to:\n%s", exps[0].Source)
	}
	if !strings.Contains(exps[1].Source, `"jpy" -> Some("Yen \${not interpolated}")`) {
		t.Errorf("currency_name expands to:\n%s", exps[1].Source)
	}
}

// A value of the wrong type is the checker's error at its CSV cell, with
// the extension's hint; a bad row and a repeated key are the extension's
// own diagnostics, in the CSV.
func TestExtension_DiagnosticsLandInTheCSV(t *testing.T) {
	dir := copyFixture(t)
	csv := filepath.Join(dir, "rates", "data", "rates.csv")
	main := filepath.Join(dir, "rates", "main.nomi")

	writeFile(t, csv, "code,basis_points\nusd,9200\ngbp,1.5\n")
	text := checkText(t, main)
	for _, want := range []string{
		"case branch type mismatch: expected Maybe<Int>, got Maybe<Float>",
		csv + ":3:5",
		"a value of `rate` is a `Int`",
	} {
		if !strings.Contains(text, want) {
			t.Errorf("the check does not say %q:\n%s", want, text)
		}
	}

	writeFile(t, csv, "code,basis_points\nusd,9200\neur,1,2\nusd,9300\n")
	text = checkText(t, main)
	for _, want := range []string{
		csv + ":3:1",
		"this row has 3 cells; a const_table row is a key and a value",
		csv + ":4:1",
		"duplicate key usd: line 2 has it already",
	} {
		if !strings.Contains(text, want) {
			t.Errorf("the check does not say %q:\n%s", want, text)
		}
	}

	os.Remove(csv)
	text = checkText(t, main)
	if !strings.Contains(text, "no file data/rates.csv") || !strings.Contains(text, "tables.nomi:4:54") {
		t.Errorf("a missing table is not reported at the body:\n%s", text)
	}
}

// The extension's ProgramCheck sees every declaration of its keyword:
// two tables reading one file is an error at the second.
func TestExtension_ProgramCheck(t *testing.T) {
	dir := copyFixture(t)
	writeFile(t, filepath.Join(dir, "rates", "more.nomi"), "import constkit.const_table\n\npub const_table! again(code: String) -> Int `rates.csv`\n")
	writeFile(t, filepath.Join(dir, "rates", "main.nomi"), "import {\n    more\n    std/io\n    tables\n}\n\nfn main() {\n    io.print(Maybe.with_default(tables.rate(\"usd\"), 0) + Maybe.with_default(more.again(\"usd\"), 0))\n}\n")
	text := checkText(t, filepath.Join(dir, "rates", "main.nomi"))
	if !strings.Contains(text, "`again` reads data/rates.csv too; a table is read by one const_table") || !strings.Contains(text, "tables.nomi:4:54") {
		t.Errorf("the ProgramCheck's error is missing:\n%s", text)
	}
}

// An extension is a pure function of what it is given: one that reaches
// an effect, loops, allocates without bound or fails is an error at the
// declaration, saying so.
func TestExtension_Sandbox(t *testing.T) {
	steps, memory := extensionSteps, extensionMemory
	extensionSteps, extensionMemory = 2_000_000, 64<<20
	t.Cleanup(func() { extensionSteps, extensionMemory = steps, memory })
	cases := []struct {
		name, body, helpers, want string
	}{
		{"effect", "        io.print(\"expanding\")\n        Declaration.error(decl, \"no\")", "",
			"the extension `gen` (module ext) could not expand `gen! answer`: its `expand` has effects, which an extension may not have while a program is checked ("},
		{"loop", "        spin(0)", "\nfn spin(n: Int) -> Expansion {\n    spin(n + 1)\n}\n",
			"could not expand `gen! answer`: `expand` did not finish within 2000000 steps and 10s"},
		{"memory", "        grow(\"x\")", "\nfn grow(s: String) -> Expansion {\n    grow(s + s)\n}\n",
			"could not expand `gen! answer`: `expand` allocated more than 64 MiB"},
		{"fault", "        _ = Iter.reduce([1], fn a, b -> a / (b - 1), from: 0)\n        Declaration.error(decl, \"no\")", "",
			"could not expand `gen! answer`: `expand` failed: "},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			ExtensionCacheForTest()
			app := extensionModules(t, genExtension(c.body, c.helpers), map[string]string{"main.nomi": genMain})
			text := checkText(t, filepath.Join(app, "main.nomi"))
			if !strings.Contains(text, c.want) || !strings.Contains(text, "main.nomi:6:1") {
				t.Errorf("got:\n%s\nwant it to hold %q at the declaration", text, c.want)
			}
		})
	}
}

// An expansion writes Nomi source; its imports are its own, and a
// request's sites are the module's declarations of a keyword.
func TestExtension_SourceImportsAndSites(t *testing.T) {
	body := `        names = sites
            |> Iter.map(fn site -> "\"${site.name}\"")
            |> String.join(", ")
        visibility = if decl.public { "pub " } else { "" }
        Source.new()
        |> Source.add("import std/strings\n\n${visibility}fn ${decl.name}() -> String {\n    strings.String.to_upper([${names}] |> String.join(\"+\"))\n}\n")
        |> Source.expansion()`
	src := genExtension(body, "")
	app := extensionModules(t, src, map[string]string{
		"main.nomi":  "import {\n    ext.gen\n    other\n    std/io\n}\n\ngen! answer\n\nfn main() {\n    io.print(answer())\n    io.print(other.question())\n}\n",
		"other.nomi": "import ext.gen\n\npub gen! question\n",
	})
	if got, want := runText(t, filepath.Join(app, "main.nomi")), "ANSWER+QUESTION\nANSWER+QUESTION\n"; got != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
}

// An expansion that copies a type the declaration names (`gen! origin ->
// Point`) uses the declaring file's import of it: the import is not
// unused. An import neither the file nor the expansion names still is.
func TestExtension_ExpansionUsesTheDeclaringFilesImports(t *testing.T) {
	body := `        result = decl.result |> Maybe.map(fn r -> r.text) |> Maybe.with_default("Int")
        Source.new()
        |> Source.add("fn ${decl.name}() -> ${result} {\n    #${result}{x: 7}\n}\n")
        |> Source.expansion()`
	main := "import {\n    ext.gen\n    shapes.{Point, Size}\n    std/io\n}\n\ngen! origin -> Point\n\nfn main() {\n    io.print(origin().x)\n}\n"
	shapes := "pub struct Point {\n    x: Int\n}\n\npub struct Size {\n    w: Int\n}\n"
	app := extensionModules(t, genExtension(body, ""), map[string]string{"main.nomi": main, "shapes.nomi": shapes})
	text := checkText(t, filepath.Join(app, "main.nomi"))
	if strings.Contains(text, "'Point' is unused") {
		t.Fatalf("the import the expansion uses is reported unused:\n%s", text)
	}
	if !strings.Contains(text, "imported name 'Size' is unused") {
		t.Fatalf("the import nothing uses is not reported:\n%s", text)
	}
	writeFile(t, filepath.Join(app, "main.nomi"), strings.Replace(main, "{Point, Size}", "Point", 1))
	if got := runText(t, filepath.Join(app, "main.nomi")); got != "7\n" {
		t.Errorf("got %q", got)
	}
}

// A `once` an expansion declares is lowered as one the file wrote.
func TestExtension_ExpansionDeclaresAOnce(t *testing.T) {
	body := `        Source.new()
        |> Source.add("once ${decl.name}: List<Int> = [1, 2, 3] |> Iter.map(fn n -> n * 2) |> Iter.to_list()\n")
        |> Source.expansion()`
	main := "import {\n    ext.gen\n    std/io\n}\n\ngen! doubled\n\nfn main() {\n    io.print(doubled)\n}\n"
	app := extensionModules(t, genExtension(body, ""), map[string]string{"main.nomi": main})
	if text := checkText(t, filepath.Join(app, "main.nomi")); text != "" {
		t.Fatalf("the program does not check:\n%s", text)
	}
	if got := runText(t, filepath.Join(app, "main.nomi")); got != "[2, 4, 6]\n" {
		t.Errorf("got %q", got)
	}
}

// Declaring, importing and staging.
func TestExtension_DeclaringAndImporting(t *testing.T) {
	ok := genExtension("        Source.new() |> Source.add(\"fn ${decl.name}() -> Int {\\n    42\\n}\\n\") |> Source.expansion()", "")
	cases := []struct {
		name string
		ext  string
		main string
		want string
	}{
		{"imported", ok, genMain, ""},
		{"aliased", ok, strings.Replace(strings.Replace(genMain, "ext.gen", "ext.{gen as constant}", 1), "gen! answer", "constant! answer", 1), ""},
		{"not imported", ok, strings.Replace(genMain, "    ext.gen\n", "", 1), "unknown declaration keyword `gen!`"},
		{"private", strings.Replace(ok, "pub extension gen", "extension gen", 1), "import ext.gen\n\ngen! answer\n\nfn main() {\n}\n", "'gen' is private and cannot be imported"},
		{"no impl", strings.Replace(ok, "impl Extension for Gen", "impl Gen", 1), genMain, "`Gen` implements no `Extension` in this file, so the extension `gen` has nothing to run"},
		{"unknown type", strings.Replace(ok, "pub extension gen: Gen", "pub extension gen: Missing", 1), genMain, "Missing"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			app := extensionModules(t, c.ext, map[string]string{"main.nomi": c.main})
			text := checkText(t, filepath.Join(app, "main.nomi"))
			if c.want == "" {
				if text != "" {
					t.Fatalf("the program does not check:\n%s", text)
				}
				if got := runText(t, filepath.Join(app, "main.nomi")); got != "42\n" {
					t.Errorf("got %q", got)
				}
				return
			}
			if !strings.Contains(text, c.want) {
				t.Errorf("got:\n%s\nwant it to hold %q", text, c.want)
			}
		})
	}
}

// A module cannot use an extension it declares: its code runs before the
// module is checked.
func TestExtension_Staging(t *testing.T) {
	dir := t.TempDir()
	writeFile(t, filepath.Join(dir, "nomi.toml"), "[module]\nname = \"ext\"\nentry_points = [\"main\"]\n")
	writeFile(t, filepath.Join(dir, "go.mod"), "module ext\n\ngo 1.27.0\n")
	writeFile(t, filepath.Join(dir, "gen.nomi"), genExtension("        Source.expansion(Source.new())", ""))
	writeFile(t, filepath.Join(dir, "main.nomi"), strings.Replace(genMain, "ext.gen", "gen.gen", 1))
	text := checkText(t, filepath.Join(dir, "main.nomi"))
	want := "`gen!` is an extension this module declares, and a module cannot use its own extensions"
	if !strings.Contains(text, want) {
		t.Errorf("got:\n%s\nwant it to hold %q", text, want)
	}
}

// A request may name only files under the declaring module's root.
func TestExtension_RequestStaysInTheModule(t *testing.T) {
	src := strings.Replace(genExtension("        Source.expansion(Source.new())", ""), `#Request{files: [], sites: ["gen"]}`, `#Request{files: ["../ext/ext.nomi"], sites: []}`, 1)
	app := extensionModules(t, src, map[string]string{"main.nomi": "import ext.gen\n\ngen! answer\n\nfn main() {\n}\n"})
	text := checkText(t, filepath.Join(app, "main.nomi"))
	if !strings.Contains(text, "asks to read \"../ext/ext.nomi\", which is not under the module root") {
		t.Errorf("got:\n%s", text)
	}
}

// An expansion is cached by everything it read: checking again runs
// nothing, and an edit to the table runs it again.
func TestExtension_Cache(t *testing.T) {
	ExtensionCacheForTest()
	dir := copyFixture(t)
	main := filepath.Join(dir, "rates", "main.nomi")
	before := ExpansionRunsForTest()
	if text := checkText(t, main); text != "" {
		t.Fatal(text)
	}
	first := ExpansionRunsForTest() - before
	if first != 2 {
		t.Fatalf("the first check ran %d expansions, want 2", first)
	}
	if text := checkText(t, main); text != "" {
		t.Fatal(text)
	}
	if again := ExpansionRunsForTest() - before - first; again != 0 {
		t.Errorf("a second check ran %d expansions, want 0", again)
	}
	writeFile(t, filepath.Join(dir, "rates", "data", "rates.csv"), "code,basis_points\nusd,9300\n")
	if got := runText(t, main); !strings.HasPrefix(got, "9300\n") {
		t.Errorf("after the edit the program prints:\n%s", got)
	}
	if edited := ExpansionRunsForTest() - before - first; edited != 1 {
		t.Errorf("an edit to one table ran %d expansions, want 1", edited)
	}
}

// The step limit is set from what a realistic expansion takes: the
// fixture's const_table over tables of 100 and 1,000 rows. The log reports
// the measurement.
func TestExtensionExpansionCost(t *testing.T) {
	dir := copyFixture(t)
	tables := filepath.Join(dir, "rates", "tables.nomi")
	writeFile(t, tables, "import constkit.const_table\n\npub const_table! rate(code: String) -> Int `rates.csv`\n")
	perRow := map[int]int64{}
	for _, rows := range []int{1000, 10000} {
		var b strings.Builder
		b.WriteString("code,basis_points\n")
		for i := range rows {
			fmt.Fprintf(&b, "c%d,%d\n", i, i)
		}
		writeFile(t, filepath.Join(dir, "rates", "data", "rates.csv"), b.String())
		ExtensionCacheForTest()
		start := time.Now()
		exps, err := Expansions(tables)
		if err != nil || len(exps) != 1 || len(exps[0].Errors) > 0 {
			t.Fatalf("%v %+v", err, exps)
		}
		steps := lastExpansionSteps.Load()
		perRow[rows] = steps / int64(rows)
		t.Logf("const_table over %d rows: %d steps, %d per row, %s with the build", rows, steps, perRow[rows], time.Since(start).Round(time.Millisecond))
	}
	if perRow[10000]*500_000 > extensionSteps {
		t.Errorf("a 500,000-row table would take %d steps, more than the limit %d", perRow[10000]*500_000, extensionSteps)
	}
}

// bandPosition matches a position in the synthesized band (line 2^30 and
// up), which no file has and a diagnostic must never show.
var bandPosition = regexp.MustCompile(`:\d{7,}:\d+`)

// A related location in an expansion's code moves to what the span map
// says it was made from, and one the map does not cover to the
// declaration, saying it is in the code the extension generated: never to a
// line of the band.
func TestExtension_RelatedLocationsInTheExpansionMove(t *testing.T) {
	cases := []struct {
		name, result, want string
	}{
		{"unmapped", `Source.add("Int")`, "the return type is declared here (in the code the extension `gen` generated for `gen! answer`; `nomi expand` prints it)"},
		{"mapped", `Source.mapped("Int", Declaration.name_span(decl))`, "the return type is declared here"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			body := `        Source.new()
        |> Source.add("pub fn ${decl.name}() -> ")
        |> ` + c.result + `
        |> Source.add(" {\n    \"text\"\n}\n")
        |> Source.expansion()`
			app := extensionModules(t, genExtension(body, ""), map[string]string{"main.nomi": genMain})
			text := checkText(t, filepath.Join(app, "main.nomi"))
			if !strings.Contains(text, "return type mismatch: expected Int, got String") {
				t.Fatalf("the mismatch is not reported:\n%s", text)
			}
			if !strings.Contains(text, filepath.Join(app, "main.nomi")+":6:6: note: "+c.want) {
				t.Errorf("the return type is not placed at the declaration's name with %q:\n%s", c.want, text)
			}
			if c.name == "mapped" && strings.Contains(text, "in the code the extension") {
				t.Errorf("a mapped return type is said to be in generated code:\n%s", text)
			}
			if bandPosition.MatchString(text) {
				t.Errorf("a position in the band reaches the user:\n%s", text)
			}
		})
	}
}

// An extension that could not expand a declaration declared nothing, so
// what the rest of the program says follows from that: its errors are
// reported alone. One that expanded a declaration and reported an error
// about it (a function that keeps its signature) is not a failure, and
// the program's own errors are reported beside it.
func TestExtension_AFailedExpansionIsReportedAlone(t *testing.T) {
	body := `        case decl.name {
            "broken" -> Declaration.error(decl, "cannot expand broken")
            "stale" -> {
                e = Source.new() |> Source.add("pub fn stale() -> Int {\n    0\n}\n") |> Source.expansion()
                #{..e, diagnostics: Declaration.error(decl, "stale is out of date").diagnostics}
            }
            _ -> Source.new() |> Source.add("pub fn ${decl.name}() -> Int {\n    42\n}\n") |> Source.expansion()
        }`
	other := "import ext.gen\n\npub gen! broken\n\npub gen! stale\n"
	main := "import {\n    other\n    std/io\n}\n\nfn main() {\n    io.print(other.broken() + other.stale())\n    io.print(1 + \"x\")\n}\n"
	app := extensionModules(t, genExtension(body, ""), map[string]string{"main.nomi": main, "other.nomi": other})
	text := checkText(t, filepath.Join(app, "main.nomi"))
	for _, want := range []string{"cannot expand broken", "other.nomi:3:5", "stale is out of date"} {
		if !strings.Contains(text, want) {
			t.Errorf("the check does not say %q:\n%s", want, text)
		}
	}
	for _, unwanted := range []string{"has no member 'broken'", "main.nomi"} {
		if strings.Contains(text, unwanted) {
			t.Errorf("the check says %q beside the failed expansion:\n%s", unwanted, text)
		}
	}

	writeFile(t, filepath.Join(app, "other.nomi"), "import ext.gen\n\npub gen! fixed\n\npub gen! stale\n")
	writeFile(t, filepath.Join(app, "main.nomi"), strings.Replace(main, "other.broken()", "other.fixed()", 1))
	text = checkText(t, filepath.Join(app, "main.nomi"))
	for _, want := range []string{"stale is out of date", "main.nomi:8:"} {
		if !strings.Contains(text, want) {
			t.Errorf("with no failed expansion the check does not say %q:\n%s", want, text)
		}
	}
}

// A type a keyword declaration writes is the file's use of its import,
// even when the expansion does not name it.
func TestExtension_TypesADeclarationWritesAreUses(t *testing.T) {
	body := `        e = Source.new() |> Source.add("fn origin() -> Int {\n    7\n}\n") |> Source.expansion()
        #{..e, diagnostics: Declaration.error(decl, "the shape is not described yet").diagnostics}`
	main := "import {\n    ext.gen\n    shapes.{Point, Size}\n    std/io\n}\n\ngen! origin -> Point\n\nfn main() {\n    io.print(origin())\n}\n"
	shapes := "pub struct Point {\n    x: Int\n}\n\npub struct Size {\n    w: Int\n}\n"
	app := extensionModules(t, genExtension(body, ""), map[string]string{"main.nomi": main, "shapes.nomi": shapes})
	text := checkText(t, filepath.Join(app, "main.nomi"))
	if !strings.Contains(text, "the shape is not described yet") {
		t.Fatalf("the extension's error is missing:\n%s", text)
	}
	if strings.Contains(text, "'Point' is unused") {
		t.Errorf("the import the declaration names is reported unused:\n%s", text)
	}
	if !strings.Contains(text, "imported name 'Size' is unused") {
		t.Errorf("the import nothing uses is not reported:\n%s", text)
	}
}

// An extension's keyword is marked with `!` and written qualified by the
// file API object of a whole-file import (`constkit.const_table!`, under an
// alias too) or bare after an item import (`import constkit.const_table`),
// as a function is. A qualified keyword the file does not declare, a
// qualifier no import binds, a bare keyword no import brings and a keyword
// with no `!` are errors that say so, and a body's tag reaches the
// extension, which may refuse it.
func TestExtension_QualifiedKeywords(t *testing.T) {
	dir := copyFixture(t)
	tables := filepath.Join(dir, "rates", "tables.nomi")
	main := filepath.Join(dir, "rates", "main.nomi")
	const names = "\n/// What each currency is called.\npub constkit.const_table! currency_name(code: String) -> String `names.csv`\n"

	for _, src := range []string{
		"import constkit as ck\n\npub ck.const_table! rate(code: String) -> Int `rates.csv`\n\npub ck.const_table! currency_name(code: String) -> String `names.csv`\n",
		"import constkit.const_table\n\npub const_table! rate(code: String) -> Int `rates.csv`\n\npub const_table! currency_name(code: String) -> String `names.csv`\n",
		"import constkit.{const_table as table}\n\npub table! rate(code: String) -> Int `rates.csv`\n\npub table! currency_name(code: String) -> String `names.csv`\n",
	} {
		writeFile(t, tables, src)
		if text := checkText(t, main); text != "" {
			t.Fatalf("the check of\n%s\nfails:\n%s", src, text)
		}
	}

	for _, c := range []struct{ src, want, hint string }{
		{"import constkit\n\npub constkit.const_tabel! rate(code: String) -> Int `rates.csv`\n" + names,
			"tables.nomi:3:5: file `constkit` has no extension `const_tabel`", "its extension is `const_table!`"},
		{"import constkit\n\npub kit.const_table! rate(code: String) -> Int `rates.csv`\n" + names,
			"tables.nomi:3:5: `kit` names no imported file, so `kit.const_table!` names no extension", "imported whole: `import kit`"},
		{"pub const_table! rate(code: String) -> Int `rates.csv`\n\npub const_table! currency_name(code: String) -> String `names.csv`\n",
			"tables.nomi:1:5: unknown declaration keyword `const_table!`", "`mylib.const_table!` after `import mylib`"},
		{"import constkit\n\npub constkit.const_table rate(code: String) -> Int `rates.csv`\n" + names,
			"tables.nomi:3:5: `constkit.const_table` is an extension's keyword, so it is written `constkit.const_table!`", "the `!` tells a reader that a library expands the declaration"},
		{"import constkit.const_table\n\npub const_table rate(code: String) -> Int `rates.csv`\n" + names,
			"tables.nomi:3:5: `const_table` is an extension's keyword, so it is written `const_table!`", ""},
		{"import constkit\n\npub constkit.const_table! rate(code: String) -> Int Csv`rates.csv`\n" + names,
			"a const_table's body is the path of its CSV file and takes no tag: remove `Csv`", ""},
	} {
		writeFile(t, tables, c.src)
		text := checkText(t, main)
		if !strings.Contains(text, c.want) || !strings.Contains(text, c.hint) {
			t.Errorf("the check of\n%s\nsays\n%s\nwant %q and %q", c.src, text, c.want, c.hint)
		}
	}
}
