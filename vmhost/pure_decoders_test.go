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
	src: `import
    std::csv
    std::xml
end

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

pub fn xml_decode() -> Result<String, xml.Error>
    root = xml.decode("<?xml version='1.0'?><!-- c --><a x='1'>t<b/>u<?p d?></a>")?
    xml.encode(root)
end

pub fn xml_decode_bytes() -> Result<xml.Element, xml.Error>
    xml.decode_bytes(String.to_bytes("<a>\n<b>é</a>"))
end
`,
	calls: []struct{ fn, want string }{
		{"csv_decode", `Ok([["a", "b"], ["c\nd", "e"]])`},
		{"csv_decode_bytes", `Err(Syntax{column: 5, line: 1, message: "a quoted field is not closed, or has a quote in it that is not doubled"})`},
		{"csv_decode_rows", `Ok([3, 4])`},
		{"xml_decode", `Ok("<a x=\"1\">t<b/>u<?p d?></a>")`},
		{"xml_decode_bytes", `Err(Syntax{column: 5, line: 2, message: "<b> is closed by </a>"})`},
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
	const decls = `import
    std::csv
    std::xml
end

subtype CsvText String when fn text -> csv.decode(text) |> Result.is_ok()

subtype XmlText String when fn text -> xml.decode(text) |> Result.is_ok()

`
	if _, err := vmhost.LoadSource("main", decls+"fn main()\n    _: CsvText = \"a,b\\n1,2\\n\"\n    _: XmlText = \"<a>b</a>\"\nend\n"); err != nil {
		t.Fatalf("literals that decode: %v", err)
	}
	for _, c := range []struct{ literal, want string }{
		{"_: CsvText = \"a,\\\"b\"", "is not a CsvText: `fn text -> csv.decode(text) |> Result.is_ok()` is false"},
		{"_: XmlText = \"<a>\"", "is not a XmlText: `fn text -> xml.decode(text) |> Result.is_ok()` is false"},
	} {
		_, err := vmhost.LoadSource("main", decls+"fn main()\n    "+c.literal+"\nend\n")
		if err == nil || !strings.Contains(err.Error(), c.want) {
			t.Errorf("%s: %v, want an error reading %q", c.literal, err, c.want)
		}
	}
}
