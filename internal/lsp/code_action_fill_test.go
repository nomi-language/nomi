package lsp

import (
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/fileuri"
	"github.com/nomi-language/nomi/internal/format"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// fillActions opens src at uri and asks for quick fixes over every
// diagnostic the client would hold, returning the fill fixes.
func fillActions(t *testing.T, s *Server, uri, src string) []protocol.CodeAction {
	t.Helper()
	s.docs.Open(uri, src)
	snap := s.docs.Snapshot(uri)
	if snap == nil || snap.Analysis == nil {
		t.Fatal("no analysis")
	}
	diags := buildPublishedDiagnostics(uri, snap.Content, snap.Nodes, snap.Analysis, snap.Errors, snap.Analysis.TypeErrors)
	// The client echoes diagnostics back without their code (glsp drops it).
	for i := range diags {
		diags[i].Code = nil
	}
	res, err := ask(s, s.textDocumentCodeAction, &protocol.CodeActionParams{
		TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)},
		Context: protocol.CodeActionContext{
			Diagnostics: diags,
			Only:        []protocol.CodeActionKind{protocol.CodeActionKindQuickFix},
		},
	})
	if err != nil {
		t.Fatalf("code action: %v", err)
	}
	actions, _ := res.([]protocol.CodeAction)
	var out []protocol.CodeAction
	for _, a := range actions {
		if strings.HasPrefix(a.Title, "Implement missing") || strings.HasPrefix(a.Title, "Add missing") {
			out = append(out, a)
		}
	}
	return out
}

// checkFill applies the one fill fix src is offered and returns the result,
// after asserting the fix is preferred, names its diagnostics, and leaves a
// document that is `nomi fmt` output whose only errors are allowed ones.
// The fills write `todo`, so a fix that leaves any error behind fails here
// unless the test names it.
func checkFill(t *testing.T, s *Server, uri, src, title string, allowed ...string) string {
	t.Helper()
	actions := fillActions(t, s, uri, src)
	if len(actions) != 1 {
		titles := make([]string, len(actions))
		for i, a := range actions {
			titles[i] = a.Title
		}
		t.Fatalf("want one fill fix, got %q", titles)
	}
	a := actions[0]
	if a.Title != title {
		t.Errorf("title = %q, want %q", a.Title, title)
	}
	if a.IsPreferred == nil || !*a.IsPreferred {
		t.Error("fix is not preferred")
	}
	if len(a.Diagnostics) == 0 {
		t.Error("fix names no diagnostic")
	}
	edited := applyWorkspaceEdit(t, src, a, uri)
	if out, err := format.Format(edited); err != nil || out != edited {
		t.Errorf("result is not nomi fmt output (err %v):\n%s\nformatted:\n%s", err, edited, out)
	}
	s.docs.Open(uri, edited)
	snap := s.docs.Snapshot(uri)
	if len(snap.Errors) > 0 {
		t.Fatalf("result does not parse: %v\n%s", snap.Errors, edited)
	}
	for _, e := range snap.Analysis.TypeErrors {
		ok := false
		for _, m := range allowed {
			ok = ok || e.Message == m
		}
		if !ok {
			t.Errorf("result has error %d:%d %s\n%s", e.Line, e.Col, e.Message, edited)
		}
	}
	return edited
}

const fillURI = "file:///fill/main.nomi"

const fillShapeDecls = "interface Shape\n    fn area(shape: self) -> Float\n    fn name(shape: self) -> String\n\n    fn label(shape: self) -> String\n        Shape.name(shape)\n    end\nend\n\nstruct Square\n    side: Float\nend\n\n"

func TestFillFunctions_OneMissing(t *testing.T) {
	src := fillShapeDecls + "impl Shape for Square\n    fn area(square: Square) -> Float\n        square.side * square.side\n    end\nend\n"
	got := checkFill(t, NewServer(), fillURI, src, "Implement missing function 'name'")
	want := fillShapeDecls + "impl Shape for Square\n    fn area(square: Square) -> Float\n        square.side * square.side\n    end\n\n    fn name(square: Square) -> String\n        todo\n    end\nend\n"
	if got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
}

func TestFillFunctions_AllMissing(t *testing.T) {
	want := fillShapeDecls + "impl Shape for Square\n    fn area(square: Square) -> Float\n        todo\n    end\n\n    fn name(square: Square) -> String\n        todo\n    end\nend\n"
	for name, block := range map[string]string{
		"open block": "impl Shape for Square\nend\n",
		// How `nomi fmt` writes an empty block.
		"one line": "impl Shape for Square end\n",
	} {
		t.Run(name, func(t *testing.T) {
			got := checkFill(t, NewServer(), fillURI, fillShapeDecls+block, "Implement missing functions")
			if got != want {
				t.Fatalf("got\n%s\nwant\n%s", got, want)
			}
		})
	}
}

func TestFillFunctions_GenericImpl(t *testing.T) {
	decls := "struct Box<T>\n    value: T\nend\n\n"
	got := checkFill(t, NewServer(), fillURI, decls+"impl Iter for Box<T> end\n", "Implement missing function 'each_while?'")
	want := decls + "impl Iter for Box<T>\n    fn each_while?(box: Box<T>, yield: (T) -> Bool) -> Bool\n        todo\n    end\nend\n"
	if got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}

	store := "interface Store<K, V>\n    fn get(store: self, key: K) -> Option<V>\n    fn put(store: self, key: K, value: V) -> self\nend\n\nstruct Cache<T>\n    items: List<T>\nend\n\n"
	// The interface's type arguments are pinned by the function the block
	// already defines.
	get := "    fn get(cache: Cache<T>, key: Int) -> Option<T>\n        if key > 0 then List.first(cache.items) else None\n    end\n"
	got = checkFill(t, NewServer(), fillURI, store+"impl Store for Cache<T>\n"+get+"end\n", "Implement missing function 'put'")
	if want := store + "impl Store for Cache<T>\n" + get + "\n    fn put(cache: Cache<T>, key: Int, value: T) -> Cache<T>\n        todo\n    end\nend\n"; got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
}

// A header that spells the interface's type arguments, one of them the
// block's own type parameter, reports the missing functions and fills them
// with those arguments.
func TestFillFunctions_HeaderTypeArguments(t *testing.T) {
	store := "interface Store<K, V>\n    fn get(store: self, key: K) -> Option<V>\n    fn put(store: self, key: K, value: V) -> self\nend\n\nstruct Cache<T>\n    items: List<T>\nend\n\n"
	got := checkFill(t, NewServer(), fillURI, store+"impl Store<String, T> for Cache<T> end\n", "Implement missing functions",
		"parameter 'cache' is never read",
		"parameter 'key' is never read",
		"parameter 'value' is never read")
	want := store + "impl Store<String, T> for Cache<T>\n    fn get(cache: Cache<T>, key: String) -> Option<T>\n        todo\n    end\n\n    fn put(cache: Cache<T>, key: String, value: T) -> Cache<T>\n        todo\n    end\nend\n"
	if got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
}

func TestFillFunctions_ImportedInterface(t *testing.T) {
	dir := writeProject(t, map[string]string{
		"engine.nomi": "pub interface Powered\n    fn label(e: self) -> String\n\n    open fn describe(e: self, _loud: Bool = False) -> String\n        Powered.label(e)\n    end\nend\n",
	})
	uri := fileuri.FromPath(filepath.Join(dir, "main.nomi"))
	decls := "struct Motor\n    name: String\nend\n\n"
	got := checkFill(t, NewServer(), uri, "import engine.Powered\n\n"+decls+"impl Powered for Motor end\n", "Implement missing function 'label'")
	if !strings.Contains(got, "impl Powered for Motor\n    fn label(motor: Motor) -> String\n        todo\n    end\nend\n") {
		t.Fatalf("got\n%s", got)
	}
	got = checkFill(t, NewServer(), uri, "import engine\n\n"+decls+"impl engine.Powered for Motor end\n", "Implement missing function 'label'")
	if !strings.Contains(got, "fn label(motor: Motor) -> String\n        todo\n    end") {
		t.Fatalf("got\n%s", got)
	}
}

func TestFillFunctions_NotOfferedWhenComplete(t *testing.T) {
	src := fillShapeDecls + "impl Shape for Square\n    fn area(square: Square) -> Float\n        square.side * square.side\n    end\n\n    fn name(_square: Square) -> String\n        \"square\"\n    end\nend\n"
	if got := fillActions(t, NewServer(), fillURI, src); len(got) != 0 {
		t.Fatalf("offered %d fixes for a complete impl", len(got))
	}
}

const fillPointDecls = "struct Point\n    x:     Int\n    y:     Int\n    z:     Int\n    label: String = \"\"\nend\n\n"

func TestFillFields_OneLine(t *testing.T) {
	body := func(lit string) string {
		return fillPointDecls + "fn main()\n    p = " + lit + "\n    _sum = p.x + p.y + p.z\nend\n"
	}
	got := checkFill(t, NewServer(), fillURI, body("Point{x: 1, y: 2}"), "Add missing field 'z'")
	if want := body("Point{x: 1, y: 2, z: todo}"); got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
	got = checkFill(t, NewServer(), fillURI, body("Point{y: 2}"), "Add missing fields")
	if want := body("Point{y: 2, x: todo, z: todo}"); got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
	got = checkFill(t, NewServer(), fillURI, body("Point{}"), "Add missing fields")
	if want := body("Point{x: todo, y: todo, z: todo}"); got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
}

func TestFillFields_MultiLine(t *testing.T) {
	body := func(lit string) string {
		return fillPointDecls + "fn main()\n    p = " + lit + "\n\n    _sum = p.x + p.y + p.z\nend\n"
	}
	got := checkFill(t, NewServer(), fillURI, body("Point{\n        x:     1,\n        label: \"a\",\n    }"), "Add missing fields")
	if want := body("Point{\n        x:     1,\n        label: \"a\",\n        y:     todo,\n        z:     todo,\n    }"); got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
}

func TestFillFields_WideLiteralBreaksAsFmtDoes(t *testing.T) {
	decls := "struct Request\n    method_name:         String\n    destination_address: String\n    request_body_text:   String\nend\n\n"
	src := decls + "fn main()\n    r = Request{method_name: \"GET\", destination_address: \"https://example.com/a/b/c\"}\n    _m = r.method_name\nend\n"
	got := checkFill(t, NewServer(), fillURI, src, "Add missing field 'request_body_text'")
	if !strings.Contains(got, "        request_body_text:   todo,\n    }") {
		t.Fatalf("the literal did not break:\n%s", got)
	}
}

func TestFillFields_VariantLiteral(t *testing.T) {
	decls := "enum Shape\n    Rect {width: Int, height: Int}\n    Dot\nend\n\n"
	src := decls + "fn make() -> Shape\n    .Rect{width: 1}\nend\n"
	got := checkFill(t, NewServer(), fillURI, src, "Add missing field 'height'")
	if want := decls + "fn make() -> Shape\n    .Rect{width: 1, height: todo}\nend\n"; got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
}

func TestFillFields_NotOfferedWhenComplete(t *testing.T) {
	src := fillPointDecls + "fn main()\n    p = Point{x: 1, y: 2, z: 3}\n    _sum = p.x + p.y + p.z\nend\n"
	if got := fillActions(t, NewServer(), fillURI, src); len(got) != 0 {
		t.Fatalf("offered %d fixes for a complete literal", len(got))
	}
}

const fillColorDecls = "enum Color\n    Red\n    Green\n    Rgb Int\n    Named {name: String, code: Int}\nend\n\n"

func TestFillArms_Missing(t *testing.T) {
	body := func(arms string) string {
		return fillColorDecls + "fn f(c: Color) -> Int\n    case c\n" + arms + "    end\nend\n"
	}
	got := checkFill(t, NewServer(), fillURI, body("        .Red    -> 1\n        .Green  -> 2\n        .Rgb(n) -> n\n"), "Add missing arm .Named{name:,")
	if want := body("        .Red                 -> 1\n        .Green               -> 2\n        .Rgb(n)              -> n\n        .Named{name:, code:} -> todo\n"); got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
	got = checkFill(t, NewServer(), fillURI, body("        .Green -> 2\n"), "Add missing arms")
	if want := body("        .Green               -> 2\n        .Red                 -> todo\n        .Rgb(value)          -> todo\n        .Named{name:, code:} -> todo\n"); got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
}

// The arms of a `case` that is a binding's value, on the line below the
// name, are written at its arms' indentation.
func TestFillArms_BoundCase(t *testing.T) {
	body := func(arms string) string {
		return fillColorDecls + "fn f(c: Color) -> Int\n    n =\n        case c\n" + arms + "        end\n\n    n + 1\nend\n"
	}
	got := checkFill(t, NewServer(), fillURI, body("            .Red    -> 1\n            .Green  -> 2\n            .Rgb(v) -> v\n"), "Add missing arm .Named{name:,")
	if want := body("            .Red                 -> 1\n            .Green               -> 2\n            .Rgb(v)              -> v\n            .Named{name:, code:} -> todo\n"); got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
}

func TestFillArms_Nested(t *testing.T) {
	src := fillColorDecls + "fn f(a: Color, b: Option<Color>) -> Int\n    case a\n        .Red ->\n            case b\n                Some(.Red) -> 1\n                None       -> 0\n            end\n\n        _ ->\n            2\n    end\nend\n"
	got := checkFill(t, NewServer(), fillURI, src, "Add missing arm .Some(value)")
	want := fillColorDecls + "fn f(a: Color, b: Option<Color>) -> Int\n    case a\n        .Red ->\n            case b\n                Some(.Red)   -> 1\n                None         -> 0\n                .Some(value) -> todo\n            end\n\n        _ ->\n            2\n    end\nend\n"
	if got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
}

func TestFillArms_NotOfferedWhenExhaustive(t *testing.T) {
	for name, arms := range map[string]string{
		"every variant": "        .Red -> 1\n        .Green -> 2\n        .Rgb(n) -> n\n        .Named{code:, ..} -> code\n",
		"catch-all":     "        .Red -> 1\n        _ -> 0\n",
	} {
		t.Run(name, func(t *testing.T) {
			src := fillColorDecls + "fn f(c: Color) -> Int\n    case c\n" + arms + "    end\nend\n"
			if got := fillActions(t, NewServer(), fillURI, src); len(got) != 0 {
				t.Fatalf("offered %d fixes for an exhaustive case", len(got))
			}
		})
	}
}

// In a document that is not `nomi fmt` output the fix writes its own
// layout and touches nothing else.
func TestFill_UnformattedDocumentKeepsItsLayout(t *testing.T) {
	// `Rgb(Int)` is not how `nomi fmt` writes a payload.
	decls := "enum Color\n    Red\n    Rgb(Int)\nend\n\n" + fillPointDecls
	cases := []struct{ name, src, want string }{
		{
			"impl",
			decls + fillShapeDecls + "impl Shape for Square\n    fn area(square: Square) -> Float\n        square.side\n    end\nend\n",
			decls + fillShapeDecls + "impl Shape for Square\n    fn area(square: Square) -> Float\n        square.side\n    end\n\n    fn name(square: Square) -> String\n        todo\n    end\nend\n",
		},
		{
			"multi-line literal without a trailing comma",
			decls + "fn main()\n    p = Point{\n        x: 1\n    }\n    _s = p.x\nend\n",
			decls + "fn main()\n    p = Point{\n        x: 1,\n        y: todo,\n        z: todo,\n    }\n    _s = p.x\nend\n",
		},
		{
			"case",
			decls + "fn f(c: Color) -> Int\n    case c\n        .Red -> 1\n    end\nend\n",
			decls + "fn f(c: Color) -> Int\n    case c\n        .Red -> 1\n        .Rgb(value) -> todo\n    end\nend\n",
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			actions := fillActions(t, NewServer(), fillURI, c.src)
			if len(actions) != 1 {
				t.Fatalf("want one fill fix, got %d", len(actions))
			}
			if got := applyWorkspaceEdit(t, c.src, actions[0], fillURI); got != c.want {
				t.Fatalf("got\n%s\nwant\n%s", got, c.want)
			}
		})
	}
}

// Where a binding named `todo` is in scope, a bare `todo` would read it, so
// a fill writes the placeholder with a reason there: in a literal inside
// the binding's scope, and in a stub whose parameters bind `todo`.
func TestFill_WritesAReasonWhereTodoNamesABinding(t *testing.T) {
	body := func(lit string) string {
		return fillPointDecls + "fn make(todo: Int) -> Point\n    _ = todo\n    " + lit + "\nend\n"
	}
	got := checkFill(t, NewServer(), fillURI, body("Point{x: 1, y: 2}"), "Add missing field 'z'")
	if want := body(`Point{x: 1, y: 2, z: todo "fill in"}`); got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
	outside := fillPointDecls + "fn make() -> Point\n    Point{x: 1, y: 2}\nend\n\nfn other(todo: Int) -> Int\n    todo\nend\n"
	got = checkFill(t, NewServer(), fillURI, outside, "Add missing field 'z'")
	if want := strings.Replace(outside, "Point{x: 1, y: 2}", "Point{x: 1, y: 2, z: todo}", 1); got != want {
		t.Fatalf("outside the binding's scope: got\n%s\nwant\n%s", got, want)
	}

	decls := "interface Step\n    fn run(step: self, todo: Int) -> Int\nend\n\nstruct Walk\n    n: Int\nend\n\n"
	got = checkFill(t, NewServer(), fillURI, decls+"impl Step for Walk end\n", "Implement missing function 'run'")
	if want := decls + "impl Step for Walk\n    fn run(walk: Walk, todo: Int) -> Int\n        todo \"fill in\"\n    end\nend\n"; got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
}
