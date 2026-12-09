package parser

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// A struct's body holds its fields, its `when` rule, then its own items:
// functions, host functions and once bindings, each with its visibility,
// doc comment and attached tests.
func TestParseStructBody_Items(t *testing.T) {
	sd := parseSingleStructDef(t, `struct Box<T>
  value: T
  count: Int
  when count >= 0

  /// The box's value.
  pub fn get(b: Box<T>) -> T
    b.value
  end

  private fn helper(b: Box<T>) -> Int
    b.count
  end

  //! assert Box.twice(2) == 4
  fn twice(n: Int) -> Int
    n * 2
  end

  pub once empty: Int = 0

  host fn native(n: Int) -> Int
end`)
	if len(sd.Fields) != 2 || sd.Rule == nil {
		t.Fatalf("fields = %d, rule = %v: the items took the fields or the rule", len(sd.Fields), sd.Rule)
	}
	if len(sd.Items) != 5 {
		t.Fatalf("items = %d, want 5", len(sd.Items))
	}
	get, ok := sd.Items[0].(*ast.FuncDef)
	if !ok || get.Name != "get" || get.Visibility != ast.Public || get.Doc != "The box's value." {
		t.Errorf("item 0 = %#v", sd.Items[0])
	}
	if helper, ok := sd.Items[1].(*ast.FuncDef); !ok || helper.Visibility != ast.Private {
		t.Errorf("item 1 = %#v, want a private function", sd.Items[1])
	}
	if twice, ok := sd.Items[2].(*ast.FuncDef); !ok || len(twice.AttachedTests) != 1 {
		t.Errorf("item 2 = %#v, want a function with one attached test", sd.Items[2])
	}
	if once, ok := sd.Items[3].(*ast.OnceBinding); !ok || once.Name != "empty" || once.Visibility != ast.Public {
		t.Errorf("item 3 = %#v, want `pub once empty`", sd.Items[3])
	}
	if host, ok := sd.Items[4].(*ast.ExternFunc); !ok || host.Name != "native" {
		t.Errorf("item 4 = %#v, want `host fn native`", sd.Items[4])
	}
}

// An enum's body holds its variants, then its own items.
func TestParseEnumBody_Items(t *testing.T) {
	ed := parseSingleEnumDef(t, `enum Shape
  Dot
  Ring Int

  once unit: Shape = Shape.Dot

  fn size(s: Shape) -> Int
    1
  end
end`)
	if len(ed.Variants) != 2 {
		t.Fatalf("variants = %d, want 2", len(ed.Variants))
	}
	if len(ed.Items) != 2 {
		t.Fatalf("items = %d, want 2", len(ed.Items))
	}
	if _, ok := ed.Items[0].(*ast.OnceBinding); !ok {
		t.Errorf("item 0 = %T, want a once binding", ed.Items[0])
	}
	if fn, ok := ed.Items[1].(*ast.FuncDef); !ok || fn.Name != "size" {
		t.Errorf("item 1 = %#v, want fn size", ed.Items[1])
	}
}

// A field, a variant or a rule after a body's first item is refused at
// itself, saying it comes before the functions; so is an item the body
// cannot hold.
func TestParseTypeBody_ItemsComeLast(t *testing.T) {
	cases := []struct {
		name, src, want string
		line, col       int
	}{
		{"field after a function", "struct P\n  x: Int\n\n  fn f() -> Int\n    1\n  end\n\n  y: Int\nend\n",
			"a struct's fields come before its functions", 8, 3},
		{"rule after a function", "struct P\n  x: Int\n\n  fn f() -> Int\n    1\n  end\n\n  when x > 0\nend\n",
			"a struct's `when` rule comes before its functions", 8, 3},
		{"variant after a function", "enum Q\n  A\n\n  fn f() -> Int\n    1\n  end\n\n  B\nend\n",
			"an enum's variants come before its functions", 8, 3},
		{"export fn", "struct P\n  x: Int\n\n  export fn f() -> Int\n    1\n  end\nend\n",
			"a function in an enum or struct body cannot be exported: `export fn` declares a top-level function", 4, 3},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			_, errs := ParseWithRecovery(lexer.Lex(c.src))
			if len(errs) == 0 {
				t.Fatalf("the parser accepts %q", c.src)
			}
			e := errs[0]
			if e.Message != c.want || e.Line != c.line || e.Col != c.col {
				t.Errorf("got %d:%d %q, want %d:%d %q", e.Line, e.Col, e.Message, c.line, c.col, c.want)
			}
		})
	}
}
