package lsp

import (
	"strings"
	"testing"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// A `must` leaves the expression after it as it was: hover and
// go-to-definition on a call's function, signature help inside its argument
// list and completion of an argument answer as they do without the `must`.
const unwrapSource = `import std::io

/// Halves an even number.
fn half(n: Int) -> Result<Int, String>
  if Int.remainder(n, 2) == 0 then
    Ok(n / 2)
  else
    Err("odd")
  end
end

fn main()
  count = 4
  io.inspect(must half(count))
  io.inspect(must Map.get({"a" => 1}, "a"))
end
`

func openUnwrapProject(t *testing.T, text string) (*Server, string) {
	t.Helper()
	return openProject(t, map[string]string{
		"nomi.toml": "[package]\nname = \"app\"\nentry_points = [\"main\"]\n",
		"main.nomi": text,
	}, "main.nomi")
}

func TestUnwrap_HoverAndDefinitionNameTheFunction(t *testing.T) {
	s, uri := openUnwrapProject(t, unwrapSource)
	at := offsetPosition(unwrapSource, strings.Index(unwrapSource, "must half(count)")+len("must ")+1)
	hover, _ := hoverAt(t, unwrapSource, at)
	if !strings.Contains(hover, "fn half(n: Int) -> Result<Int, String>") || !strings.Contains(hover, "Halves an even number.") {
		t.Errorf("hover on `half` in `must half(count)` = %q, want half's signature and doc", hover)
	}
	if loc := definitionAt(t, s, uri, at); loc.Range.Start.Line != 3 {
		t.Errorf("definition of `half` in `must half(count)` = line %d, want line 3 (the fn)", loc.Range.Start.Line)
	}
	get := offsetPosition(unwrapSource, strings.Index(unwrapSource, "get(")+1)
	if hover, _ = hoverAt(t, unwrapSource, get); !strings.Contains(hover, "fn get(") {
		t.Errorf("hover on `get` in `must Map.get(...)` = %q, want Map.get's signature", hover)
	}
}

func TestUnwrap_SignatureHelpAndCompletion(t *testing.T) {
	s, uri := openUnwrapProject(t, unwrapSource)
	res, err := ask(s, s.textDocumentSignatureHelp, &protocol.SignatureHelpParams{
		TextDocumentPositionParams: protocol.TextDocumentPositionParams{
			TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)},
			Position:     protocol.Position{Line: 13, Character: uint32(len("  io.inspect(must half(co"))},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	if res == nil || len(res.Signatures) != 1 || !strings.Contains(res.Signatures[0].Label, "half(n: Int)") {
		t.Fatalf("signature help in `must half(co` = %+v, want half's signature", res)
	}
	src := strings.Replace(unwrapSource, "must half(count)", "must half(cou"+cursorMark+")", 1)
	text, pos := splitCursor(t, src)
	s.docs.SetText(uri, text)
	mustItem(t, completeAt(t, s, uri, pos), "count")
}

// An unwrapped pipe stage's hover writes the `must` and names the
// unwrapped result.
func TestUnwrap_PipeStageHover(t *testing.T) {
	runPipeHoverCases(t, []pipeHoverCase{
		{"an unwrapped stage", `fn main()
  n = "4" ▮|> must String.to_int()
  io.inspect(n)
end
`, "`String` → `must String.to_int(s)` → `Int`\n\n```nomi\nfn to_int(s: String) -> Option<Int>\n```\n\nThe piped value fills `s`."},
	})
}
