package completion

import (
	"strings"
	"testing"
)

// classifyAt classifies the position marked in src.
func classifyAt(t *testing.T, src string) completionContext {
	t.Helper()
	off := strings.Index(src, cursorMark)
	content := src[:off] + src[off+len(cursorMark):]
	return classifyCompletion(content, off)
}


// TestClassifyCompletion pins what the reparsed tree says each position is,
// including half-typed and broken input.
func TestClassifyCompletion(t *testing.T) {
	tests := []struct {
		name string
		src  string
		want ctxKind
	}{
		{"empty file", "‸\n", ctxTopLevel},
		{"top-level word", "pu‸\n", ctxTopLevel},
		{"statement start", "fn f()\n  ret‸\nend\n", ctxStatement},
		{"statement in an unclosed body", "fn f()\n  x = 1\n  ‸\n", ctxStatement},
		{"binding value", "fn f()\n  x = ‸\nend\n", ctxExpr},
		{"call argument", "fn f()\n  foo(1, ‸)\nend\n", ctxExpr},
		{"call argument, unclosed", "fn f()\n  foo(1, ‸\nend\n", ctxExpr},
		{"owner member", "fn f()\n  String.‸\nend\n", ctxMember},
		{"owner member, typed", "fn f()\n  String.tr‸\nend\n", ctxMember},
		{"value member", "fn f()\n  p.‸\nend\n", ctxMember},
		{"chained member", "fn f()\n  a.b.‸\nend\n", ctxMember},
		{"pipe stage", "fn f()\n  xs |> ‸\nend\n", ctxPipe},
		{"pipe stage, typed", "fn f()\n  xs |> ma‸\nend\n", ctxPipe},
		{"pipe owner member", "fn f()\n  xs |> Iter.‸\nend\n", ctxMember},
		{"dot variant alone", "fn f() -> Color\n  .‸\nend\n", ctxDotVariant},
		{"dot variant argument", "fn f()\n  paint(.‸)\nend\n", ctxDotVariant},
		{"dot variant after ==", "fn f()\n  if c == .‸\nend\n", ctxDotVariant},
		{"dot variant typed", "fn f()\n  x: Color = .Re‸\nend\n", ctxDotVariant},
		{"type annotation", "fn f(x: ‸) {}\n", ctxType},
		{"type annotation typed", "fn f(x: Str‸) {}\n", ctxType},
		{"return type", "fn f() -> ‸ end\n", ctxType},
		{"struct literal field", "fn f()\n  p = Point{x: 1, ‸}\nend\n", ctxStructField},
		{"struct literal field, unclosed", "fn f()\n  p = Point{x: 1, ‸\nend\n", ctxStructField},
		{"struct update field", "fn f()\n  p = {..base, ‸}\nend\n", ctxStructField},
		{"remainder", "fn f()\n  p = a %b‸\nend\n", ctxExpr},
		{"case arm", "fn f(c: Color)\n  case c\n    ‸\n  end\nend\n", ctxCaseArm},
		{"second case arm", "fn f(c: Color)\n  case c\n    .Red -> 1\n    ‸\n  end\nend\n", ctxCaseArm},
		{"import path", "import ‸\n", ctxImportPath},
		{"import path segment", "import std::‸\n", ctxImportPath},
		{"import selector", "import std::io.{‸}\n", ctxImportName},
		{"group line", "group \"g\"\n  ‸\nend\n", ctxTestGroup},
		{"group after boot", "group \"g\"\n  boot server.boot(s)\n  se‸\nend\n", ctxTestGroup},
		{"group boot call", "group \"g\"\n  boot ‸\nend\n", ctxTestBoot},
		{"with target", "fn f()\n  with App.‸\nend\n", ctxMember},
		{"string literal", "fn f()\n  x = \"a‸b\"\nend\n", ctxNone},
		{"comment", "fn f()\n  // com‸\nend\n", ctxNone},
		{"parameter name", "fn f(na‸: Int) {}\n", ctxNone},
		{"parameter name without a type", "fn f(na‸) {}\n", ctxParamName},
		{"parameter name, unclosed", "fn f(a: Int, na‸\n", ctxParamName},
		{"parameter type, unclosed", "fn f(a: ‸\n", ctxType},
		{"lambda parameter name", "fn f()\n  g = fn na‸ -> 1\nend\n", ctxNone},
		{"predicate name", "fn f()\n  is_empty‸\nend\n", ctxStatement},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got := classifyAt(t, tt.src)
			if got.kind != tt.want {
				t.Fatalf("kind = %d, want %d", got.kind, tt.want)
			}
		})
	}
}


func TestClassifyCompletion_Details(t *testing.T) {
	c := classifyAt(t, "fn f()\n  xs |> Iter.ma‸p(g)\nend\n")
	if c.kind != ctxMember || c.pipeLHS == nil || c.prefix != "ma" {
		t.Fatalf("pipe member: kind %d, pipe %v, prefix %q", c.kind, c.pipeLHS, c.prefix)
	}
	if !c.nextIsParen {
		// The word runs to `map`; the `(` after it is already written.
		t.Fatalf("nextIsParen = false for `Iter.ma‸p(g)`")
	}
	c = classifyAt(t, "fn f()\n  is_empty‸\nend\n")
	if c.prefix != "is_empty" {
		t.Fatalf("prefix = %q, want is_empty", c.prefix)
	}
	c = classifyAt(t, "import std::io.{‸}\n")
	if c.importStmt == nil {
		t.Fatal("import selector: no import statement")
	}
	c = classifyAt(t, "import a::b::‸\n")
	if c.importSeg != 2 {
		t.Fatalf("import segment = %d, want 2", c.importSeg)
	}
	c = classifyAt(t, "group \"g\"\n  clock .Virtual\n  boot server.boot(s)\n  ‸\nend\n")
	if !c.groupHas["clock"] || !c.groupHas["boot"] || c.groupHas["setup"] {
		t.Fatalf("group lines above the cursor = %v, want clock and boot", c.groupHas)
	}
}


