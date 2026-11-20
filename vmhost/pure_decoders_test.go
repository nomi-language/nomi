package vmhost_test

import (
	"context"
	"errors"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/vmhost"
)

// decoders holds a module of functions that each call one std function
// whose operands and result are plain values and which makes no handle
// that outlives the call, and what each answers.
var decoders = struct {
	src   string
	calls []struct{ fn, want string }
}{
	src: `import std::csv

pub fn csv_decode() -> Result<List<List<String>>, csv.Error>
    csv.decode("a,b\n\"c\nd\",e\n")
end

pub fn csv_decode_bytes() -> Result<List<List<String>>, csv.Error>
    csv.decode_bytes(String.to_bytes("a,\"b"))
end

pub fn csv_decode_rows() -> Result<List<Int>, csv.Error>
    rows = csv.decode_rows("name,age\n\nAda,36\n\"Al\nan\",41\n")?
    Ok(rows |> Iter.map(.line) |> Iter.to_list())
end
`,
	calls: []struct{ fn, want string }{
		{"csv_decode", `Ok([["a", "b"], ["c\nd", "e"]])`},
		{"csv_decode_bytes", `Err(Syntax{column: 5, line: 1, message: "a quoted field is not closed, or has a quote in it that is not doubled"})`},
		{"csv_decode_rows", `Ok([3, 4])`},
	},
}

// Each decoder has no effect: a module whose list is empty calls it, and
// it answers as it does over a stream.
func TestEffects_DecodersOfPlainValuesHaveNone(t *testing.T) {
	dir := t.TempDir()
	writeFiles(t, dir, map[string]string{
		"nomi.toml":     "[module]\nname = \"app\"\n\n[capabilities.self]\nstd = []\n",
		"decoders.nomi": decoders.src,
	})
	p, err := vmhost.Load(filepath.Join(dir, "decoders.nomi"))
	if err != nil {
		t.Fatal(err)
	}
	for _, c := range decoders.calls {
		v, err := p.Call(context.Background(), c.fn)
		var ce *vmhost.CapabilityError
		switch {
		case errors.As(err, &ce):
			t.Errorf("%s has an effect: %v", c.fn, err)
		case err != nil:
			t.Errorf("%s: %v", c.fn, err)
		case rt.DisplayText(v) != c.want:
			t.Errorf("%s = %s, want %s", c.fn, rt.DisplayText(v), c.want)
		}
	}
}

// A subtype's rule may decode text, since decoding has no effect: a
// literal is checked by decoding it when the program is compiled.
func TestEffects_ARuleMayDecodeText(t *testing.T) {
	const decls = `import std::csv

subtype CsvText String when fn text -> csv.decode(text) |> Result.is_ok()

`
	if _, err := vmhost.LoadSource("main", decls+"fn main()\n    _: CsvText = \"a,b\\n1,2\\n\"\nend\n"); err != nil {
		t.Fatalf("a literal that decodes: %v", err)
	}
	_, err := vmhost.LoadSource("main", decls+"fn main()\n    _: CsvText = \"a,\\\"b\"\nend\n")
	const want = "is not a CsvText: `fn text -> csv.decode(text) |> Result.is_ok()` is false"
	if err == nil || !strings.Contains(err.Error(), want) {
		t.Fatalf("a literal that does not decode: %v, want an error reading %q", err, want)
	}
}
