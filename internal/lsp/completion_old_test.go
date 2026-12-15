package lsp

import "testing"

// Completion offers `old` in the value of a field or key of an update, a
// `Struct.update` patch's included, at any depth, and not in a literal with
// no spread or outside any literal.
func TestCompletion_OldInAnUpdatesFieldValue(t *testing.T) {
	const decls = "struct P\n  n: Int\n  m: Int\nend\n\nfn f(p: P) -> P\n"
	for _, tc := range []struct {
		name string
		line string
		want bool
	}{
		{"a field's value", "  {..p, n: o", true},
		{"a call in a field's value", "  {..p, n: Int.abs(o", true},
		{"a nested update", "  {..p, n: {.., n: o", true},
		{"a map key's value", "  {..{\"a\" => 1}, \"a\" => o", true},
		{"a Struct.update patch's field value", "  Struct.update(p, {n: o", true},
		{"a call in a piped Struct.update patch", "  p |> Struct.update({n: Int.abs(o", true},
		{"a patch passed to another function", "  g({n: o", false},
		{"a literal with no spread", "  {n: o", false},
		{"a binding's value", "  x = o", false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			uri := "file:///a/old_completion.nomi"
			s := NewServer()
			s.docs.Open(uri, decls+tc.line+"\nend\n")
			got := completionLabels(t, s, uri, 6, len(tc.line))
			if got["old"] != tc.want {
				t.Errorf("offers `old`: %v, want %v", got["old"], tc.want)
			}
		})
	}
}
