package parser

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// A keyword declaration is read by the general rule
// `[pub] keyword name [(params)] [-> type] [raw body]`, each part after the
// name optional, whatever the keyword.
func TestParseKeywordDeclarations(t *testing.T) {
	cases := []struct {
		name, src            string
		keyword, declName    string
		public, params, body bool
		nparams              int
		result               string
		value                string
	}{
		{"message", "pub message cart_items(count: Int) `{$count :integer} items`\n", "message", "cart_items", true, true, true, 1, "", "{$count :integer} items"},
		{"bare", "database main\n", "database", "main", false, false, false, 0, "", ""},
		{"body only", "noun item `{{item}}`\n", "noun", "item", false, false, true, 0, "", "{{item}}"},
		{"empty params", "message hello() `Hello`\n", "message", "hello", false, true, true, 0, "", "Hello"},
		{"result", "query user_by_email(email: String) -> Maybe<User> `select 1`\n", "query", "user_by_email", false, true, true, 1, "Maybe<User>", "select 1"},
		{"multi-line body", "message status(state: Status) `\n    .input {$state :string}\n    .match $state\n    * {{x}}\n    `\n", "message", "status", false, true, true, 1, "", ".input {$state :string}\n.match $state\n* {{x}}"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			nodes, err := Parse(lexer.Lex(c.src))
			if err != nil {
				t.Fatal(err)
			}
			d, ok := nodes[0].(*ast.KeywordDecl)
			if !ok {
				t.Fatalf("got %T, want *ast.KeywordDecl", nodes[0])
			}
			if d.Keyword != c.keyword || d.Name != c.declName || d.Public != c.public || d.HasParams != c.params || len(d.Params) != c.nparams {
				t.Errorf("got %+v", d)
			}
			got := ""
			if d.ReturnTypeExpr != nil {
				got = d.ReturnTypeExpr.TypeString()
			}
			if got != c.result {
				t.Errorf("result %q, want %q", got, c.result)
			}
			if (d.Body != nil) != c.body || d.Body != nil && d.Body.Value != c.value {
				t.Errorf("body %+v, want %q", d.Body, c.value)
			}
		})
	}
}

// The keyword's and the name's positions, and where each byte of a
// multi-line body is in the source.
func TestParseKeywordDeclPositions(t *testing.T) {
	src := "/// The status.\npub message status(state: Status) `\n    .input {$state :string}\n    * {{x}}\n    `\n"
	nodes, err := Parse(lexer.Lex(src))
	if err != nil {
		t.Fatal(err)
	}
	d := nodes[0].(*ast.KeywordDecl)
	if d.Line != 2 || d.Col != 5 || d.NameLine != 2 || d.NameCol != 13 || d.Doc != "The status." {
		t.Fatalf("keyword %d:%d, name %d:%d, doc %q", d.Line, d.Col, d.NameLine, d.NameCol, d.Doc)
	}
	// `$state` on the body's first line is at 3:13, `{{x}}` on its second at 4:7.
	for _, c := range []struct{ offset, line, col int }{{8, 3, 13}, {26, 4, 7}} {
		if l, col := d.BodyPosition(c.offset); l != c.line || col != c.col {
			t.Errorf("offset %d at %d:%d, want %d:%d", c.offset, l, col, c.line, c.col)
		}
	}
	one, err := Parse(lexer.Lex("message hi `Hi {$name}`\n"))
	if err != nil {
		t.Fatal(err)
	}
	if l, col := one[0].(*ast.KeywordDecl).BodyPosition(3); l != 1 || col != 16 {
		t.Errorf("one-line offset 3 at %d:%d, want 1:16", l, col)
	}
}

// `[pub] extension name: Type` declares a keyword; it is no keyword
// declaration.
func TestParseExtensionDecl(t *testing.T) {
	nodes, err := Parse(lexer.Lex("/// Tables from CSV.\npub extension const_table: ConstTable\n"))
	if err != nil {
		t.Fatal(err)
	}
	d, ok := nodes[0].(*ast.ExtensionDecl)
	if !ok {
		t.Fatalf("got %T, want *ast.ExtensionDecl", nodes[0])
	}
	if d.Name != "const_table" || !d.Public || d.Impl.TypeString() != "ConstTable" || d.Doc != "Tables from CSV." {
		t.Errorf("got %+v", d)
	}
	if d.Line != 2 || d.Col != 5 || d.NameLine != 2 || d.NameCol != 15 {
		t.Errorf("keyword %d:%d, name %d:%d", d.Line, d.Col, d.NameLine, d.NameCol)
	}
	for _, c := range []struct{ src, want string }{
		{"extension const_table\n", "an `extension` declaration names the type whose impls expand it: write `extension const_table: Type`"},
		{"extension const_table: ConstTable `x`\n", "unexpected x in an `extension` declaration; it is `extension name: Type`"},
	} {
		_, errs := ParseWithRecovery(lexer.Lex(c.src))
		if len(errs) == 0 {
			t.Fatalf("the parser accepts %q", c.src)
		}
		if errs[0].Message != c.want {
			t.Errorf("%q: got %q, want %q", c.src, errs[0].Message, c.want)
		}
	}
}

func TestParseKeywordDeclRefusals(t *testing.T) {
	cases := []struct {
		name, src, want string
		line, col       int
	}{
		{"quoted body", "message hi \"Hi\"\n", "the body of a `message` declaration is a raw string: write it between backticks", 1, 12},
		{"trailing", "message hi `Hi` 3\n", "unexpected 3 in a `message` declaration; it is `message name(params) -> Type `body``, each part after the name optional", 1, 17},
		{"in a body", "fn main() {\n    message hi `Hi`\n}\n", "", 0, 0},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			nodes, errs := ParseWithRecovery(lexer.Lex(c.src))
			if c.want == "" {
				// In a body two names in a row are no declaration.
				if len(errs) == 0 {
					if _, ok := nodes[0].(*ast.KeywordDecl); ok {
						t.Fatalf("a keyword declaration was read inside a body")
					}
				}
				return
			}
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
