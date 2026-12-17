package analysis

import (
	"fmt"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
	"github.com/nomi-language/nomi/internal/suggest"
)

// A `_` read as a value is an error (checkDiscardRead), and it also works
// as a typed hole, as in Idris, Agda and Haskell: its error says what type
// the place it stands in expects, and which values in scope have that
// type. A program with a hole never runs, so writing `_` where an
// expression goes asks the checker what fits there.

// maxHoleCandidates is the most values a hole's help lists.
const maxHoleCandidates = 8

// holeHints is e with the hole's help: the type expected at n, and the
// values in scope there that have it, nearest binding first, when any
// does. e is unchanged when nothing gives the place a type.
func (c *checker) holeHints(e TypeError, n *ast.Ident) TypeError {
	if c.fa == nil {
		return e
	}
	want := c.fa.ExpectedTypes[n]
	if want == nil || hasUnsolved(want) {
		return e
	}
	shown := c.typef("%s", want)
	e = e.WithHint(fmt.Sprintf("as a hole, it stands for a value of type `%s`", shown))
	names := c.holeCandidates(n, want)
	if len(names) == 0 {
		return e
	}
	return e.WithHint(fmt.Sprintf("in scope with that type: %s", strings.Join(backquoted(names), ", ")))
}

// hasUnsolved reports whether t is or holds an inference variable no
// constraint solved, which a hole's help cannot name.
func hasUnsolved(t Type) bool {
	return strings.Contains(fmt.Sprint(resolveTypeVar(t)), "?")
}

// holeCandidates are the names of the values in scope at n whose type fits
// want: parameters and bindings declared before n, nearest first, then
// `once` values and functions, then nullary enum variants, each group in
// name order, at most maxHoleCandidates.
func (c *checker) holeCandidates(n *ast.Ident, want Type) []string {
	pos := Pos{Line: n.Line, Col: n.Col}
	scope := c.fa.ScopeAt(pos)
	if scope == nil {
		return nil
	}
	type cand struct {
		name  string
		group int
		at    Pos
	}
	var cands []cand
	seen := map[string]bool{}
	for _, sym := range scope.AllVisible() {
		if sym == nil || sym.Type == nil || seen[sym.Name] || strings.HasPrefix(sym.Name, "_") || !suggest.Suggestable(sym.Name) {
			continue
		}
		group := 0
		switch sym.Kind {
		case SymbolParam, SymbolBinding:
			if sym.Pos.Line == 0 || posBefore(pos, sym.Pos) {
				continue
			}
		case SymbolOnce, SymbolFunction:
			group = 1
		case SymbolEnumVariant:
			if _, payload := sym.Type.(*FuncType); payload {
				continue
			}
			group = 2
		default:
			continue
		}
		if !c.fitsInto(want, sym.Type) {
			continue
		}
		seen[sym.Name] = true
		cands = append(cands, cand{sym.Name, group, sym.Pos})
	}
	sort.SliceStable(cands, func(i, j int) bool {
		a, b := cands[i], cands[j]
		if a.group != b.group {
			return a.group < b.group
		}
		if a.group == 0 && a.at != b.at {
			return posBefore(b.at, a.at)
		}
		return a.name < b.name
	})
	var out []string
	for _, c := range cands {
		if len(out) == maxHoleCandidates {
			break
		}
		out = append(out, c.name)
	}
	return out
}

// checkDiscardRead reports `_` read as a value. When the `_` is an argument
// of a call, as another language's partial application writes it
// (`f(_, 1)`), the help writes the call as a lambda of its `_`s, in the
// order they are written, and the call's other `_`s draw no error of their
// own: one mistake, one error.
func (c *checker) checkDiscardRead(n *ast.Ident) Type {
	if c.discardsReported[n] {
		return nil
	}
	e := errAt(n, "`_` is a discard name, not a value")
	if call := c.discardHolder(n); call != nil {
		e = e.WithHint(c.discardLambdaHint(call, n))
	}
	c.report(c.holeHints(e, n))
	return nil
}

// discardLambdaHint is the help for the `_` n, an argument of call: call
// written as a lambda of each of its `_`s. A pipe's stage takes the piped
// value at every `_`, as one parameter.
func (c *checker) discardLambdaHint(call *ast.Call, n *ast.Ident) string {
	stage := c.isPipeStage(call)
	var holes []*ast.Ident
	for _, a := range call.Args {
		if na, named := a.(*ast.NamedArg); named {
			a = na.Value
		}
		if id, ok := a.(*ast.Ident); ok && id.Name == "_" {
			holes = append(holes, id)
			if id != n {
				if c.discardsReported == nil {
					c.discardsReported = map[*ast.Ident]bool{}
				}
				c.discardsReported[id] = true
			}
		}
	}
	count := len(holes)
	if stage {
		count = 1
	}
	params := lambdaParamNames(call, count)
	named := map[*ast.Ident]string{}
	for i, h := range holes {
		named[h] = params[min(i, len(params)-1)]
	}
	cp := *call
	cp.Args = make([]ast.Node, len(call.Args))
	for i, a := range call.Args {
		switch v := a.(type) {
		case *ast.Ident:
			if name, ok := named[v]; ok {
				a = &ast.Ident{Name: name, Line: v.Line, Col: v.Col}
			}
		case *ast.NamedArg:
			if id, ok := v.Value.(*ast.Ident); ok && named[id] != "" {
				na := *v
				na.Value = &ast.Ident{Name: named[id], Line: id.Line, Col: id.Col}
				a = &na
			}
		}
		cp.Args[i] = a
	}
	lambda := "fn " + strings.Join(params, ", ") + " -> " + format.RenderNode(&cp)
	if stage {
		return "a pipe fills the first argument; write `|> then " + lambda + "`"
	}
	return "for a function of the missing arguments, write a lambda: `" + lambda + "`"
}

// isPipeStage reports whether call is the stage of a pipe the checker is
// inside (exprStack).
func (c *checker) isPipeStage(call *ast.Call) bool {
	for _, n := range c.exprStack {
		if b, ok := n.(*ast.Binary); ok && b.Op == "|>" && b.Right == ast.Node(call) {
			return true
		}
	}
	return false
}

// discardHolder is the call whose argument the `_` n is, when the checker
// reached n through it (exprStack).
func (c *checker) discardHolder(n *ast.Ident) *ast.Call {
	for i := len(c.exprStack) - 1; i >= 0; i-- {
		switch p := c.exprStack[i].(type) {
		case *ast.Ident:
			if p == n {
				continue
			}
			return nil
		case *ast.NamedArg:
			continue
		case *ast.Call:
			if ownsArg(p, n) {
				return p
			}
			return nil
		case *ast.Binary:
			// A pipe checks its stage's arguments itself.
			if call, ok := p.Right.(*ast.Call); ok && p.Op == "|>" && ownsArg(call, n) {
				return call
			}
			return nil
		default:
			return nil
		}
	}
	return nil
}

// ownsArg reports whether n is one of call's arguments, positional or
// named.
func ownsArg(call *ast.Call, n ast.Node) bool {
	for _, a := range call.Args {
		if na, named := a.(*ast.NamedArg); named {
			a = na.Value
		}
		if a == n {
			return true
		}
	}
	return false
}

// lambdaParamNames is a parameter name for each of count parameters of a
// lambda written around n, none of them a name n reads: `x` for one, `a`,
// `b`, ... for several.
func lambdaParamNames(n ast.Node, count int) []string {
	used := map[string]bool{}
	ast.Inspect(n, func(m ast.Node) bool {
		if id, ok := m.(*ast.Ident); ok {
			used[id.Name] = true
		}
		return true
	})
	pool := []string{"x", "y", "z", "v", "w"}
	if count > 1 {
		pool = []string{"a", "b", "c", "d", "e", "f", "g", "h"}
	}
	var out []string
	for _, name := range pool {
		if len(out) == count {
			break
		}
		if !used[name] {
			out = append(out, name)
		}
	}
	for i := 1; len(out) < count; i++ {
		if name := fmt.Sprintf("x%d", i); !used[name] {
			out = append(out, name)
		}
	}
	return out
}
