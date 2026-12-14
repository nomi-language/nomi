package parser

import (
	"github.com/nomi-language/nomi/internal/ast"
	"testing"
)

// TestParseConcurrentBlock_LiteralBody — `concurrent scope` with 42 as its body produces a
// ConcurrentBlock node with a Block body containing the integer literal.
// Asserts position info, body wiring, and node type — not just absence
// of error.
func TestParseConcurrentBlock_LiteralBody(t *testing.T) {
	src := `fn main() -> Int
  concurrent scope
    42
  end
end`
	nodes := parse(t, src)
	fn := nodes[0].(*ast.FuncDef)
	if len(fn.Body.Stmts) != 1 {
		t.Fatalf("expected 1 stmt in main, got %d", len(fn.Body.Stmts))
	}
	exprStmt, ok := fn.Body.Stmts[0].(*ast.ExprStmt)
	if !ok {
		t.Fatalf("expected ExprStmt wrapping ConcurrentBlock, got %T", fn.Body.Stmts[0])
	}
	cb, ok := exprStmt.Expr.(*ast.ConcurrentBlock)
	if !ok {
		t.Fatalf("expected *ast.ConcurrentBlock, got %T", exprStmt.Expr)
	}
	if cb.Line == 0 || cb.Col == 0 {
		t.Errorf("expected Line/Col on concurrent-block, got line=%d col=%d", cb.Line, cb.Col)
	}
	if cb.Body == nil {
		t.Fatalf("expected Body, got nil")
	}
	if len(cb.Body.Stmts) != 1 {
		t.Fatalf("expected 1 stmt in concurrent body, got %d", len(cb.Body.Stmts))
	}
	intStmt, ok := cb.Body.Stmts[0].(*ast.ExprStmt)
	if !ok {
		t.Fatalf("expected ExprStmt wrapping IntLit in body, got %T", cb.Body.Stmts[0])
	}
	if _, ok := intStmt.Expr.(*ast.IntLit); !ok {
		t.Errorf("expected IntLit, got %T", intStmt.Expr)
	}
}

// TestParseConcurrentBlock_SpawnAwait — the canonical layer-1 smoke
// shape: a binding wrapping `Task.spawn(scope, fn -> ...)`, then `Task.await(x)` as the
// tail expression. Asserts body has two statements (binding + call) so
// the parser produces a well-formed AST the analyzer and checker can
// walk.
func TestParseConcurrentBlock_SpawnAwait(t *testing.T) {
	src := `fn main() -> Int
  concurrent scope
    x = Task.spawn(scope, fn -> 42)
    Task.await(x)
  end
end`
	nodes := parse(t, src)
	fn := nodes[0].(*ast.FuncDef)
	exprStmt := fn.Body.Stmts[0].(*ast.ExprStmt)
	cb, ok := exprStmt.Expr.(*ast.ConcurrentBlock)
	if !ok {
		t.Fatalf("expected ConcurrentBlock, got %T", exprStmt.Expr)
	}
	if cb.Body == nil {
		t.Fatalf("expected Body, got nil")
	}
	if got := len(cb.Body.Stmts); got != 2 {
		t.Fatalf("expected 2 stmts in concurrent body, got %d", got)
	}
	if _, ok := cb.Body.Stmts[0].(*ast.Binding); !ok {
		t.Errorf("expected first stmt to be *ast.Binding (x = Task.spawn(...)), got %T", cb.Body.Stmts[0])
	}
	tailStmt, ok := cb.Body.Stmts[1].(*ast.ExprStmt)
	if !ok {
		t.Fatalf("expected second stmt to be ExprStmt (Task.await(x)), got %T", cb.Body.Stmts[1])
	}
	if _, ok := tailStmt.Expr.(*ast.Call); !ok {
		t.Errorf("expected tail expr to be Call (Task.await(x)), got %T", tailStmt.Expr)
	}
}

// A `concurrent` block may bind one name on its opening line, which the
// node holds as its Scope; a bare block holds none.
func TestParseConcurrentBlock_BindsAScopeName(t *testing.T) {
	src := `fn main() -> Int
  concurrent scope // the block's scope
    42
  end
end

fn bare() -> Int
  concurrent
    1
  end
end`
	nodes := parse(t, src)
	cb := nodes[0].(*ast.FuncDef).Body.Stmts[0].(*ast.ExprStmt).Expr.(*ast.ConcurrentBlock)
	if cb.Scope == nil || cb.Scope.Name != "scope" || cb.Scope.Line != 2 || cb.Scope.Col != 14 {
		t.Fatalf("Scope = %+v, want `scope` at 2:14", cb.Scope)
	}
	if len(cb.Body.Stmts) != 1 {
		t.Fatalf("expected 1 stmt in the body, got %d", len(cb.Body.Stmts))
	}
	bare := nodes[1].(*ast.FuncDef).Body.Stmts[0].(*ast.ExprStmt).Expr.(*ast.ConcurrentBlock)
	if bare.Scope != nil {
		t.Fatalf("a bare block's Scope = %+v, want nil", bare.Scope)
	}
}

// At file level, as in a body, `concurrent scope` opens a block as a bare
// `concurrent` does, and is never a keyword declaration; the analysis
// reports either one there as an expression outside a function.
func TestParseConcurrentBlock_NamedAtFileLevel(t *testing.T) {
	src := `concurrent scope
  1
end

concurrent
  2
end`
	nodes := parse(t, src)
	if len(nodes) != 2 {
		t.Fatalf("expected 2 nodes, got %d: %#v", len(nodes), nodes)
	}
	for i, want := range []string{"scope", ""} {
		cb, ok := nodes[i].(*ast.ExprStmt).Expr.(*ast.ConcurrentBlock)
		if !ok {
			t.Fatalf("node %d is %T, want a concurrent block", i, nodes[i].(*ast.ExprStmt).Expr)
		}
		got := ""
		if cb.Scope != nil {
			got = cb.Scope.Name
		}
		if got != want {
			t.Errorf("node %d binds %q, want %q", i, got, want)
		}
		if len(cb.Body.Stmts) != 1 {
			t.Errorf("node %d: expected 1 stmt in the body, got %d", i, len(cb.Body.Stmts))
		}
	}
}

// `concurrent` is a name wherever it does not end its line or stand before
// one name that does: bound, read in an expression, passed, or a field's
// owner.
func TestParseConcurrent_IsANameElsewhere(t *testing.T) {
	src := `fn main() -> Int
  concurrent = 1
  x = concurrent + 1
  y = g(concurrent, x)
  z = concurrent.count
  y + z
end`
	nodes := parse(t, src)
	ast.Inspect(nodes[0], func(n ast.Node) bool {
		if _, ok := n.(*ast.ConcurrentBlock); ok {
			t.Fatalf("parsed a concurrent block in %q", src)
		}
		return true
	})
	if got := len(nodes[0].(*ast.FuncDef).Body.Stmts); got != 5 {
		t.Fatalf("expected 5 statements, got %d", got)
	}
}
