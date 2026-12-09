package lsp

import (
	"strings"
	"testing"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// A `type` over a struct writes the struct's braces: each label of its
// literal, its pattern and an update of it is the struct's field, so hover,
// go-to-definition, references and rename reach the field from each.
const distinctStructFieldsSrc = `import std::io

struct User
  name: String
  age: Int = 30
end

type Admin User end

fn main()
  a = Admin{name: "Ada", age: 36}
  Admin{name: n, ..} = a
  b = {..a, name: "Bea"}
  Admin{name: m, ..} = b
  io.print(n)
  io.print(m)
end
`

func TestDistinctStructFields_LabelsAreTheStructsFields(t *testing.T) {
	src := distinctStructFieldsSrc
	decl := at(t, src, 3, "name", 1)
	sites := []protocol.Position{
		decl,
		at(t, src, 10, "name", 1), // the literal's label
		at(t, src, 11, "name", 1), // the pattern's label
		at(t, src, 12, "name", 1), // the update's label
		at(t, src, 13, "name", 1),
	}
	var want, wantEdits []string
	for _, p := range sites {
		want = append(want, span(p, "name"))
		wantEdits = append(wantEdits, span(p, "name")+"=>title")
	}
	want, wantEdits = sorted(want...), sorted(wantEdits...)
	for i, start := range sites {
		if got := referencesAt(t, src, start); strings.Join(got, " ") != strings.Join(want, " ") {
			t.Errorf("references from site %d = %v, want %v", i, got, want)
		}
		if got := renameAt(t, src, start, "title"); strings.Join(got, " ") != strings.Join(wantEdits, " ") {
			t.Errorf("rename from site %d = %v, want %v", i, got, wantEdits)
		}
	}

	uri := "file:///distinct_struct_fields.nomi"
	server := NewServer()
	server.docs.Open(uri, src)
	for i, label := range sites[1:] {
		if got, want := appFieldHover(t, server, uri, label), "```nomi\nname: String\n```"; got != want {
			t.Errorf("hover on label %d = %q, want %q", i, got, want)
		}
		locs := appFieldDefinitions(t, server, uri, label)
		wantDefinitions(t, "`name` label", locs, uri, "name", [2]uint32{decl.Line, decl.Character})
	}
}
