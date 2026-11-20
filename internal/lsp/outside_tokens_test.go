package lsp

import (
	"context"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/fileuri"
	protocol "github.com/tliron/glsp/protocol_3_16"
)

const outsideTokensMain = `import
    std::io
    store
end

fn twice(n: Int) -> Int
    n * 2
end

fn read_settings(path: String) -> String
    store.load(path)
end

fn load_config() -> String
    read_settings("settings.txt")
end

fn apply(f: (String) -> String, path: String) -> String
    f(path)
end

fn main()
    io.print(load_config())
    io.print(apply(read_settings, "other.txt"))
    io.print("${twice(2)}")
end
`

const outsideTokensStore = `import std::fs

pub fn load(path: String) -> String
    fs.read_text(path) |> Result.with_default("")
end
`

// outsideAt reports whether a semantic token starts at word, inside the
// first occurrence of needle in text, and carries the outside modifier.
func outsideAt(t *testing.T, toks []decodedSemanticToken, text, needle, word string) bool {
	t.Helper()
	i := strings.Index(text, needle)
	j := strings.Index(needle, word)
	if i < 0 || j < 0 {
		t.Fatalf("%q is not in the text, or %q not in it", needle, word)
	}
	at := i + j
	line := strings.Count(text[:at], "\n")
	col := at - (strings.LastIndex(text[:at], "\n") + 1)
	for _, tok := range toks {
		if tok.line == line && tok.col == col {
			return tok.modifiers&modOutside != 0
		}
	}
	return false
}

// semanticTokensOf is the server's semantic tokens of uri, decoded.
func semanticTokensOf(t *testing.T, c *rpcClient, uri string) []decodedSemanticToken {
	t.Helper()
	var got protocol.SemanticTokens
	if err := c.conn.Call(context.Background(), "textDocument/semanticTokens/full", map[string]any{
		"textDocument": map[string]any{"uri": uri},
	}, &got); err != nil {
		t.Fatal(err)
	}
	return decodeSemanticTokenData(got.Data)
}

// The callee of each call that reaches outside the machine carries the
// outside modifier once the lowering run has finished, as the hover there
// says what it reaches: a direct effect call, a call of the program's
// own function that reaches one through others, a function used as a
// value, and such a function's name in its declaration, in the entry and
// in another file of its program. A qualifier before the name, and a call
// that reaches nothing outside, carry none. A finished run asks the editor
// for the tokens again.
func TestSemanticTokens_OutsideModifier(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	dir := writeProject(t, map[string]string{
		"main.nomi":  outsideTokensMain,
		"store.nomi": outsideTokensStore,
		"nomi.toml":  "[module]\nname = \"app\"\nentry_points = [\"main\"]\n",
	})
	s, c := startCapabilityServer(t, dir, map[string]string{"main.nomi": outsideTokensMain, "store.nomi": outsideTokensStore})
	mainURI := fileuri.FromPath(filepath.Join(dir, "main.nomi"))
	storeURI := fileuri.FromPath(filepath.Join(dir, "store.nomi"))
	waitReachAt(t, s, c, mainURI, outsideTokensMain, "print(load_config", "Has effects: `std::io`.")
	waitReachAt(t, s, c, storeURI, outsideTokensStore, "read_text", "Has effects: `std::fs`.")
	mainToks := semanticTokensOf(t, c, mainURI)
	storeToks := semanticTokensOf(t, c, storeURI)
	for _, tc := range []struct {
		toks         []decodedSemanticToken
		text         string
		needle, word string
		want         bool
		what         string
	}{
		{mainToks, outsideTokensMain, "io.print(load_config", "print", true, "a direct effect call"},
		{mainToks, outsideTokensMain, "io.print(load_config", "io", false, "the qualifier of an effect call"},
		{mainToks, outsideTokensMain, "print(load_config()", "load_config", true, "a call of an own function that reaches outside"},
		{mainToks, outsideTokensMain, "fn load_config", "load_config", true, "the declaration of an own function that reaches outside"},
		{mainToks, outsideTokensMain, "apply(read_settings", "read_settings", true, "a function used as a value"},
		{mainToks, outsideTokensMain, "store.load(path)", "load", true, "a call of another file's function"},
		{mainToks, outsideTokensMain, "${twice(2)", "twice", false, "a pure call"},
		{mainToks, outsideTokensMain, "fn twice", "twice", false, "a pure function's declaration"},
		{storeToks, outsideTokensStore, "fs.read_text", "read_text", true, "a direct effect call in a file other than the entry"},
		{storeToks, outsideTokensStore, "fs.read_text", "fs", false, "a qualifier in a file other than the entry"},
		{storeToks, outsideTokensStore, "pub fn load", "load", true, "a declaration in a file other than the entry"},
	} {
		if got := outsideAt(t, tc.toks, tc.text, tc.needle, tc.word); got != tc.want {
			t.Errorf("%s (%q in %q): outside is %v, want %v", tc.what, tc.word, tc.needle, got, tc.want)
		}
	}
	deadline := time.Now().Add(10 * time.Second)
	for c.refreshes.Load() == 0 {
		if time.Now().After(deadline) {
			t.Fatal("no workspace/semanticTokens/refresh after the lowering run finished")
		}
		time.Sleep(5 * time.Millisecond)
	}
}

// Before any lowering run there is nothing to mark, and a server whose
// lowering is off marks nothing, so the modifier never appears without
// the run that found it.
func TestSemanticTokens_NoOutsideModifierWithoutALowering(t *testing.T) {
	saved := loweringChecksEnabled
	loweringChecksEnabled = false
	t.Cleanup(func() { loweringChecksEnabled = saved })
	dir := writeProject(t, map[string]string{
		"main.nomi":  outsideTokensMain,
		"store.nomi": outsideTokensStore,
		"nomi.toml":  "[module]\nname = \"app\"\nentry_points = [\"main\"]\n",
	})
	_, c := startCapabilityServer(t, dir, map[string]string{"main.nomi": outsideTokensMain})
	mainURI := fileuri.FromPath(filepath.Join(dir, "main.nomi"))
	c.waitDiagnostics(mainURI)
	toks := semanticTokensOf(t, c, mainURI)
	if len(toks) == 0 {
		t.Fatal("no semantic tokens")
	}
	for _, tok := range toks {
		if tok.modifiers&modOutside != 0 {
			t.Errorf("token at %d:%d carries the outside modifier with no lowering", tok.line+1, tok.col+1)
		}
	}
}
