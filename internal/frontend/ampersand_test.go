package frontend_test

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/token"
)

// Nomi has no `&` operator. A file that writes a function with `&` three
// times is refused with three errors, one at the first `&` of each, each
// with AmpersandCode and the message that says how to pass a function,
// and with no error after them about what the `&`s would have built.
func TestAmpersand_EachIsOneErrorWithItsCode(t *testing.T) {
	dir := t.TempDir()
	src := `fn add(a: Int, b: Int) -> Int
    a + b
end

fn main()
    xs = [1, 2, 3]
    ys = Iter.map(xs, &add(&1, 1)) |> Iter.to_list()
    zs = Iter.map(xs, &(&1 * 2)) |> Iter.to_list()
    f = &add(1, 2)
    dbg (ys, zs, f())
end
`
	path := filepath.Join(dir, "main.nomi")
	if err := os.WriteFile(path, []byte(src), 0o644); err != nil {
		t.Fatal(err)
	}
	_, err := frontend.New(frontend.Config{}).CheckFile(path, frontend.Mode{})
	if err == nil {
		t.Fatal("the front end accepts a program that writes `&`")
	}
	var ds frontend.Diagnostics
	if !errors.As(err, &ds) {
		t.Fatalf("not diagnostics: %v", err)
	}
	want := []struct{ line, col int }{{7, 23}, {8, 23}, {9, 9}}
	if len(ds) != len(want) {
		t.Fatalf("got %d diagnostics, want %d:\n%v", len(ds), len(want), err)
	}
	for i, d := range ds {
		if d.Line != want[i].line || d.Col != want[i].col || d.Code != token.AmpersandCode || d.Message != token.AmpersandProblem {
			t.Errorf("diagnostic %d is %d:%d [%s] %q, want %d:%d [%s] %q", i, d.Line, d.Col, d.Code, d.Message,
				want[i].line, want[i].col, token.AmpersandCode, token.AmpersandProblem)
		}
	}
}
