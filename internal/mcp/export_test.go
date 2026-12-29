package mcp

// THE CONVERSATION, for a server that is to answer the same.
//
// When NOMI_EXPORT_MCP names an empty directory, TestMCPExport holds one
// conversation with this package's server over a small project that it writes
// there, and keeps it in steps.jsonl. rust/nomi-cli/tests/mcp holds
// `nomi-rs mcp` to it, over the same project:
//
//	NOMI_EXPORT_MCP=<an empty directory> go test ./internal/mcp -run '^TestMCPExport$' -count=1
//
// Each line is a step, a JSON object with one of these:
//
//	write     the path of a file in the project, and its text
//	send      a line that the client sends, and the answer to it, null when
//	          there is none

import (
	"bufio"
	"context"
	"encoding/json"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

const exportEnv = "NOMI_EXPORT_MCP"

// exportFiles is the project, in the order that its files are written.
var exportFiles = []struct{ path, text string }{
	{"nomi.toml", "[package]\nname = \"shop\"\nentry_points = [\"main\", \"messy\", \"broken/types\", \"broken/syntax\"]\n"},
	{"prices.nomi", `/// The price of ` + "`count`" + ` of them, in cents.
///
/// A second paragraph.
pub fn total(price: Int, count: Int = 1) -> Int
    price * count
end

/// Half of it, rounded down.
pub fn half(cents: Int) -> Int
    cents / 2
end

pub fn unused(text: String) -> String
    text
end

/// What is bought.
pub struct Item
    name: String
    price: Int

    /// The label of an item.
    pub fn label(item: Item) -> String
        "é ${item.name}: ${item.price}"
    end
end
`},
	{"main.nomi", `import
    std::io
    prices
    prices.Item
end

fn main()
    item = Item{name: "tea", price: 250}
    whole = prices.total(item.price, count: 3)
    names = ["a", "b"] |> Iter.map(String.length) |> Iter.to_list()
    io.print("é 🎉 ${Item.label(item)} ${whole}")
    dbg names
end
`},
	{"prices_test.nomi", `import
    std::io
    prices
end

test "total"
    assert prices.total(5, count: 3) == 15
end

test "half"
    io.print("said")
    assert prices.half(5) == 2
end

test "is wrong"
    assert prices.total(2) == 3
end

test "rows"
    subtests [(2, 1), (4, 2)], (n, want)
        assert prices.half(n) == want
    end
end
`},
	{"tests/names.nomi", "pub fn first(of: List<String>) -> Option<String>\n    List.first(of)\nend\n"},
	{"tests/names_test.nomi", `import tests::names

test "first"
    name = names.first(["a"])
    assert name == Some("a")
end
`},
	{"broken/types.nomi", `import std::io

fn main()
    count: Int = "three"
    missing(count)
end
`},
	{"broken/syntax.nomi", "fn main()\n    let x = (1\nend\n"},
	{"broken/refused_test.nomi", "test \"one\"\n    assert 1 == \"one\"\nend\n"},
	{"messy.nomi", "fn main()\n  dbg   1  +  2\nend\n"},
}

// exporting is the conversation as it runs.
type exporting struct {
	t     *testing.T
	to    io.Writer
	from  *bufio.Scanner
	root  string
	steps []map[string]any
	asked int
}

func (e *exporting) write(path, text string) {
	e.t.Helper()
	full := filepath.Join(e.root, path)
	if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
		e.t.Fatal(err)
	}
	if err := os.WriteFile(full, []byte(text), 0o644); err != nil {
		e.t.Fatal(err)
	}
	e.steps = append(e.steps, map[string]any{"write": path, "text": text})
}

// send sends line, and keeps the answer when there is to be one.
func (e *exporting) send(line string, isAnswered bool) json.RawMessage {
	e.t.Helper()
	if _, err := io.WriteString(e.to, line+"\n"); err != nil {
		e.t.Fatal(err)
	}
	answer := json.RawMessage("null")
	if isAnswered {
		if !e.from.Scan() {
			e.t.Fatalf("no answer to %s: %v", line, e.from.Err())
		}
		answer = slices.Clone(json.RawMessage(e.from.Bytes()))
	}
	e.steps = append(e.steps, map[string]any{"send": line, "answer": answer})
	return answer
}

// ask sends a request with params, which are JSON.
func (e *exporting) ask(method, params string) json.RawMessage {
	e.t.Helper()
	e.asked++
	line, err := json.Marshal(map[string]any{
		"jsonrpc": "2.0", "id": e.asked, "method": method, "params": json.RawMessage(params),
	})
	if err != nil {
		e.t.Fatalf("%s %s: %v", method, params, err)
	}
	return e.send(string(line), true)
}

// tool calls a tool with args, which are JSON.
func (e *exporting) tool(name, args string) json.RawMessage {
	e.t.Helper()
	return e.ask("tools/call", `{"name":`+quoted(name)+`,"arguments":`+args+`}`)
}

func quoted(text string) string {
	b, _ := json.Marshal(text)
	return string(b)
}

func TestMCPExport(t *testing.T) {
	dir := os.Getenv(exportEnv)
	if dir == "" {
		t.Skip(exportEnv + " names no directory")
	}
	root := filepath.Join(dir, "project")
	if _, err := os.Stat(root); err == nil {
		t.Fatalf("%s is there already", root)
	}
	if err := os.MkdirAll(root, 0o755); err != nil {
		t.Fatal(err)
	}
	// The passes that the test tools leave out are the conversation's own.
	t.Setenv("NOMI_ARTIFACT_CACHE", t.TempDir())
	nomi := filepath.Join(t.TempDir(), "nomi")
	if out, err := exec.Command("go", "build", "-buildvcs=false", "-o", nomi, "../../cmd/nomi").CombinedOutput(); err != nil {
		t.Fatalf("building nomi: %v\n%s", err, out)
	}

	inR, inW := io.Pipe()
	outR, outW := io.Pipe()
	done := make(chan error)
	go func() {
		// The name of a build that no commit is stamped into.
		s := New(Options{Nomi: nomi, Root: root, Version: "unknown"})
		err := s.Serve(context.Background(), inR, outW)
		outW.Close()
		done <- err
	}()
	from := bufio.NewScanner(outR)
	from.Buffer(make([]byte, 64*1024), 64*1024*1024)
	e := &exporting{t: t, to: inW, from: from, root: root}
	for _, file := range exportFiles {
		e.write(file.path, file.text)
	}
	e.protocol()
	e.checks()
	e.places()
	e.searches()
	e.tests()
	e.texts()
	inW.Close()
	if err := <-done; err != nil {
		t.Fatal(err)
	}

	var lines strings.Builder
	to := json.NewEncoder(&lines)
	to.SetEscapeHTML(false)
	for _, step := range e.steps {
		if err := to.Encode(step); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(filepath.Join(dir, "steps.jsonl"), []byte(lines.String()), 0o644); err != nil {
		t.Fatal(err)
	}
	t.Logf("%d steps", len(e.steps))
}

func (e *exporting) protocol() {
	e.ask("initialize", `{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"export","version":"1"}}`)
	e.send(`{"jsonrpc":"2.0","method":"notifications/initialized"}`, false)
	e.ask("initialize", `{"protocolVersion":"1999-01-01"}`)
	e.send(`{"jsonrpc":"2.0","id":"a","method":"initialize"}`, true)
	e.ask("ping", `{}`)
	e.ask("tools/list", `{}`)
	e.ask("resources/list", `{}`)
	e.ask("prompts/list", `{}`)
	e.ask("no/such\"method", `{}`)
	// What is no request.
	e.send(`{"jsonrpc":"2.0","id":7,"result":{}}`, false)
	e.send(``, false)
	e.send(`{"jsonrpc":"2.0","id":null,"method":"ping"}`, true)
	e.send(`{"jsonrpc":"2.0","id":8,"method":`, true)
	e.send(`[]`, true)
	e.send(`{"jsonrpc":"2.0","id":9,"method":3}`, true)
	// Calls of no tool.
	e.ask("tools/call", `{"name":"no_such_tool","arguments":{}}`)
	e.ask("tools/call", `{}`)
	e.ask("tools/call", `"check"`)
	e.send(`{"jsonrpc":"2.0","id":10,"method":"tools/call"}`, true)
}

func (e *exporting) checks() {
	for _, args := range []string{
		`{"path":"main.nomi"}`,
		`{"path":"prices.nomi"}`,
		`{"path":"messy.nomi"}`,
		`{"path":"broken/types.nomi"}`,
		`{"path":"broken/syntax.nomi"}`,
		`{"path":"broken"}`,
		`{"path":"."}`,
		`{"path":"nowhere.nomi"}`,
		`{"path":"nomi.toml"}`,
		`{"path":""}`,
		`{"path":3}`,
		`{}`,
		`null`,
		`[]`,
	} {
		e.tool("check", args)
	}
	e.ask("tools/call", `{"name":"check"}`)
}

func (e *exporting) places() {
	main := filepath.Join(e.root, "main.nomi")
	places := []string{
		`{"file":"main.nomi","line":8,"col":5}`,             // item
		`{"file":"main.nomi","line":8,"col":12}`,            // Item
		`{"file":"main.nomi","line":9,"col":13}`,            // prices
		`{"file":"main.nomi","line":9,"col":20}`,            // total
		`{"file":"main.nomi","line":9,"col":31}`,            // .price
		`{"file":"main.nomi","line":10,"col":33}`,           // Iter.map
		`{"file":"main.nomi","line":11,"col":31}`,           // label, after an emoji
		`{"file":"main.nomi","line":2,"col":10}`,            // std::io
		`{"file":"main.nomi","line":6,"col":1}`,             // nothing
		`{"file":"main.nomi","line":12,"col":9}`,            // names
		`{"file":` + quoted(main) + `,"line":12,"col":9}`,   // by its whole path
		`{"file":"prices.nomi","line":4,"col":8}`,           // total, declared
		`{"file":"prices.nomi","line":18,"col":13}`,         // Item, declared
		`{"file":"tests/names_test.nomi","line":4,"col":5}`, // name, of an Option
		`{"file":"broken/types.nomi","line":4,"col":5}`,     // of a program with errors
		`{"file":"broken/syntax.nomi","line":1,"col":4}`,    // of one that does not parse
		`{"file":"main.nomi","line":99,"col":1}`,            // no such line
		`{"file":"main.nomi","line":8,"col":99}`,            // no such column
		`{"file":"main.nomi","line":0,"col":1}`,             //
		`{"file":"main.nomi"}`,                              //
		`{"file":"nowhere.nomi","line":1,"col":1}`,          //
		`{"line":1,"col":1}`,                                //
		`{"file":"main.nomi","line":"8","col":5}`,           //
		`{"file":"main.nomi","line":1.5,"col":5}`,           //
	}
	for _, name := range []string{"type_at", "definition", "references"} {
		for _, args := range places {
			e.tool(name, args)
		}
	}
	// An edit on disk is seen by the next call.
	text := textOf("main.nomi")
	e.write("main.nomi", strings.Replace(text, `|> Iter.map(String.length) |> Iter.to_list()`, `|> List.first()`, 1))
	e.tool("type_at", `{"file":"main.nomi","line":12,"col":9}`)
	e.write("main.nomi", text)
	e.tool("type_at", `{"file":"main.nomi","line":12,"col":9}`)
	// So is one of a file that the program reads, whether a tool has asked
	// about that file or not.
	e.write("prices.nomi", strings.Replace(textOf("prices.nomi"),
		"count: Int = 1) -> Int\n    price * count", "count: Int = 1) -> String\n    \"${price * count}\"", 1))
	e.tool("type_at", `{"file":"main.nomi","line":9,"col":5}`)
	e.write("prices.nomi", textOf("prices.nomi"))
	e.tool("type_at", `{"file":"main.nomi","line":9,"col":5}`)
	e.write("tests/names.nomi", strings.ReplaceAll(textOf("tests/names.nomi"), "String", "Int"))
	e.tool("type_at", `{"file":"tests/names_test.nomi","line":4,"col":5}`)
	e.write("tests/names.nomi", textOf("tests/names.nomi"))
	e.tool("type_at", `{"file":"tests/names_test.nomi","line":4,"col":5}`)
}

func textOf(path string) string {
	for _, file := range exportFiles {
		if file.path == path {
			return file.text
		}
	}
	return ""
}

func (e *exporting) searches() {
	// Every function that there is to find.
	e.tool("search_std", `{"query":"","limit":100000}`)
	for _, query := range []string{
		"trim", "Map.get", "io.print", "get", "Uuid", "sorted by", "no such thing", "  trim  ",
		"String, String -> List<String>",
		"String, Map<String, Int> -> Option<Int>",
		"K, Map<K, V> -> Option<V>",
		"List<Int> -> Option<Int>",
		"List<T> -> Option<T>",
		"List<T>, (T) -> Bool -> Option<T>",
		"(List<T>, (T) -> Bool) -> Option<T>",
		"List<T> -> Int",
		"List<String> -> String",
		"Set<Int>, (Int) -> Bool -> Bool",
		"List<T> -> Iter<T>",
		"Map<K, V> -> Iter<(K, V)>",
		"Int -> Int",
		"Int -> String",
		"PositiveInt -> NonNegativeInt",
		"PositiveInt -> Int",
		"T -> String",
		"A, B -> (A, B)",
		"Uuid -> Debug",
		"Date -> Hashable",
		"Port -> OptionFrom<Int>",
		"-> Duration",
		"() -> Duration",
		"Date, Duration -> Date",
		"String -> Result<Int, E>",
		"Int -> NoSuchType",
		"(Int) -> Int",
		"((A, B)) -> C",
		"->",
		"Int, Int, Int, Int, Int, Int -> Int",
	} {
		e.tool("search_std", `{"query":`+quoted(query)+`,"limit":60}`)
	}
	e.tool("search_std", `{"query":"to"}`)
	e.tool("search_std", `{"query":"to","limit":-1}`)
	e.tool("search_std", `{"query":"to","limit":2}`)
	e.tool("search_std", `{}`)
	e.tool("search_std", `{"query":3}`)
}

func (e *exporting) tests() {
	for _, args := range []string{
		`{"path":"prices_test.nomi"}`,
		`{"path":"prices_test.nomi"}`, // what passed is unchanged now
		`{"path":"prices_test.nomi","unchanged":true}`,
		`{"path":"prices_test.nomi","all":true}`,
		`{"path":"prices_test.nomi","changed":true}`,
		`{"path":"prices_test.nomi","all":true,"changed":true}`,
		`{"path":"prices_test.nomi","line":6}`,
		`{"path":"prices_test.nomi","line":15,"all":true}`,
		`{"path":"prices_test.nomi","line":7}`, // no test starts there
		`{"path":"tests"}`,
		`{"path":"broken/refused_test.nomi"}`,
		`{"path":"broken"}`,
		`{"path":"main.nomi"}`,
		`{"path":"nowhere_test.nomi"}`,
		`{"path":"."}`,
		`{}`,
		`{"path":"prices_test.nomi","line":"7"}`,
	} {
		e.tool("run_tests", args)
	}
	for _, args := range []string{
		`{"file":"prices.nomi","line":10}`,
		`{"file":"prices.nomi","line":4,"path":"prices_test.nomi","all":true}`,
		`{"file":"prices.nomi","line":4,"path":"prices_test.nomi","changed":true}`,
		`{"file":"tests/names.nomi","line":2,"path":"tests"}`,
		`{"file":"prices.nomi","line":13,"path":"prices_test.nomi"}`,
		`{"file":"prices.nomi","line":2,"path":"prices_test.nomi"}`,
		`{"file":"nowhere.nomi","line":2,"path":"prices_test.nomi"}`,
		`{"file":"prices.nomi"}`,
		`{"line":3}`,
		`{"file":"prices.nomi","line":10,"all":true,"changed":true}`,
	} {
		e.tool("tests_reaching", args)
	}
}

func (e *exporting) texts() {
	for _, args := range []string{
		`{"source":"fn main()\n  dbg   1\nend\n"}`,
		`{"source":"fn main()\n    dbg 1 < 2 and \"é & <b>\" == \"\"\nend\n"}`,
		`{"source":"fn main(\n"}`,
		`{"source":"fn main()\n    x = \"open\nend\n"}`,
		`{"source":""}`,
		`{"source":null}`,
		`{"source":3}`,
		`{"file":"messy.nomi"}`,
		`{"file":"main.nomi"}`,
		`{"file":"broken/syntax.nomi"}`,
		`{"file":"nowhere.nomi"}`,
		`{}`,
	} {
		e.tool("format", args)
	}
	var said struct {
		Result struct {
			StructuredContent struct{ Codes []string }
		}
	}
	if err := json.Unmarshal(e.tool("explain", `{}`), &said); err != nil {
		e.t.Fatal(err)
	}
	if len(said.Result.StructuredContent.Codes) == 0 {
		e.t.Fatal("explain lists no codes")
	}
	for _, code := range said.Result.StructuredContent.Codes {
		e.tool("explain", `{"code":`+quoted(code)+`}`)
	}
	e.tool("explain", `{"code":"no-such-code"}`)
	e.tool("explain", `{"code":3}`)
}
