package irbuild

import (
	"math/big"
	"slices"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// RefinementSite is one literal the checker typed as a refinement, which
// vmhost checks against the refinement's rules before the program runs.
type RefinementSite struct {
	// Path is the file's path, or an in-memory file's module path.
	Path string
	// Line and Col are the literal's position, EndLine and EndCol one past
	// its end (0 when unknown).
	Line, Col       int
	EndLine, EndCol int
	// Text is the literal as the source writes it.
	Text string
	// Type is the refinement the literal is checked as.
	Type string
	// Value is the literal's run-time value, the argument each step's
	// `try_from` is called with. Nil for a struct refinement's literal,
	// whose Build makes it.
	Value any
	// Build, for a struct refinement's literal, answers the record of its
	// fields its `try_from` is called with.
	Build *ir.Func
	// Steps are the refinements of the literal's chain from the base's
	// child up, each with its `try_from`'s linkage name.
	Steps []RefinementSiteStep
}

// RefinementSiteStep is one refinement a literal is checked against.
type RefinementSiteStep struct {
	// Type is the refinement's name, Rule its rule as written.
	Type, Rule string
	// TryFrom is the linkage name of its `try_from`.
	TryFrom string
}

// RefinementRuleSite is one refinement a user file declares, whose rule
// vmhost checks is pure before the program runs, whether or not a literal
// is checked against it.
type RefinementRuleSite struct {
	// Path, Line and Col are the `when` keyword's position.
	Path      string
	Line, Col int
	// Type is the refinement's name, Rule its rule as written.
	Type, Rule string
	// TryFrom is the linkage name of its `try_from`.
	TryFrom string
}

// refinementRules are the refinements this unit's file declares.
func (g *gen) refinementRules() []RefinementRuleSite {
	fa := g.srcFA()
	if fa == nil || g.stdModule != "" {
		return nil
	}
	path := fa.FilePath
	if path == "" {
		path = g.nomiPath
	}
	var out []RefinementRuleSite
	for _, n := range g.nodes {
		var name string
		var line, col int
		var rule ast.Node
		switch d := n.(type) {
		case *ast.TypeDef:
			name, rule, line, col = d.Name, d.Rule, d.RuleLine, d.RuleCol
		case *ast.StructDef:
			name, rule, line, col = d.Name, d.Rule, d.RuleLine, d.RuleCol
		}
		if rule == nil {
			continue
		}
		for _, m := range g.nodes {
			ib, isBlock := m.(*ast.ImplBlock)
			if !isBlock || ib.Interface != nil || ib.SynthOriginLine == 0 || analysis.TypeExprBaseName(ib.Receiver) != name {
				continue
			}
			for _, item := range ib.Items {
				if fd, isFn := item.(*ast.FuncDef); isFn && fd.Name == "try_from" {
					if link := g.ownerFuncLink(fd); link != "" {
						out = append(out, RefinementRuleSite{Path: path, Line: line, Col: col, Type: name, Rule: analysis.RuleText(rule), TryFrom: link})
					}
				}
			}
		}
	}
	return out
}

// refinementSites are the sites of every literal of this unit's file the
// checker typed as a distinct refinement, in source order.
func (g *gen) refinementSites() []RefinementSite {
	fa := g.srcFA()
	if fa == nil || len(fa.RefinedLiterals) == 0 || g.stdModule != "" {
		return nil
	}
	var out []RefinementSite
	for n, rec := range fa.RefinedLiterals {
		value, ok := refinementLiteralValue(n)
		if !ok {
			continue
		}
		line, col := nodePos(n)
		site := RefinementSite{Path: fa.FilePath, Line: line, Col: col, Text: renderNode(n), Type: rec.Type.String(), Value: value}
		if site.Path == "" {
			site.Path = g.nomiPath
		}
		if hs, isSpan := n.(ast.HasSpan); isSpan && !hs.GetSpan().IsZero() {
			site.EndLine, site.EndCol = hs.GetSpan().EndLine, hs.GetSpan().EndCol
		}
		for _, step := range rec.Steps {
			link := g.ownerFuncLink(step.TryFrom)
			if link == "" {
				site.Steps = nil
				break
			}
			site.Steps = append(site.Steps, RefinementSiteStep{
				Type:    step.Type.String(),
				Rule:    analysis.RefinementRule(step.Type),
				TryFrom: link,
			})
		}
		if len(site.Steps) > 0 {
			out = append(out, site)
		}
	}
	slices.SortFunc(out, func(a, b RefinementSite) int {
		if a.Line != b.Line {
			return a.Line - b.Line
		}
		return a.Col - b.Col
	})
	return out
}

// ownerFuncLink is the linkage name of fd, a function of an owner block
// (ownerimpl.go): its block's name, the receiver, which an owner block has
// none of, and its own name. "" when no module of the program or std
// declares it.
func (g *gen) ownerFuncLink(fd ast.Node) string {
	fn, ok := fd.(*ast.FuncDef)
	if !ok {
		return ""
	}
	find := func(names map[ast.Node]declName) string {
		for n, d := range names {
			ib, isBlock := n.(*ast.ImplBlock)
			if !isBlock || !slices.Contains(ib.Items, ast.Node(fn)) {
				continue
			}
			return d.String() + "[" + portableArgsKey([]kind{kindInvalid}) + "]." + fn.Name
		}
		return ""
	}
	if links := g.programLinks(); links != nil {
		if l := find(links); l != "" {
			return l
		}
	}
	return find(stdLinkNames())
}

// refinementLiteralValue is the run-time value of a literal the checker
// typed as a refinement: an Int, a Float, a String or a Bool, negated
// where the source negates it.
func refinementLiteralValue(n ast.Node) (any, bool) {
	neg := false
	if g, isGroup := n.(*ast.GroupedExpr); isGroup {
		return refinementLiteralValue(g.Expr)
	}
	if u, isUnary := n.(*ast.Unary); isUnary && u.Op == "-" {
		neg, n = true, u.Right
	}
	switch lit := n.(type) {
	case *ast.IntLit:
		if lit.Big != nil {
			z := new(big.Int).Set(lit.Big)
			if neg {
				z.Neg(z)
			}
			return rt.IntFromBig(z), true
		}
		if neg {
			return -lit.Value, true
		}
		return lit.Value, true
	case *ast.FloatLit:
		if neg {
			return -lit.Value, true
		}
		return lit.Value, true
	case *ast.StringLit:
		return lit.Value, !neg
	case *ast.TypeIdent:
		return lit.Name == "True", !neg && (lit.Name == "True" || lit.Name == "False")
	}
	return nil, false
}

// refinementCall lowers a distinct refinement's call form, `Port(8080)` or
// `net.Port(8080)`, which the checker admits only on a literal or a value
// already of the type: the argument itself. handled is false for any other
// call.
func (bl *irScalarBuilder) refinementCall(t *ast.Call) (v ir.Temp, k kind, mobile, ok, handled bool) {
	if len(t.Args) != 1 {
		return ir.NoTemp, kindInvalid, false, false, false
	}
	switch fn := t.Func.(type) {
	case *ast.TypeIdent:
		if _, isRefinement := bl.g.refinementDecl(fn.Name); !isRefinement {
			return ir.NoTemp, kindInvalid, false, false, false
		}
	case *ast.FieldAccess:
		mod, isModule := fn.Object.(*ast.Ident)
		if !isModule || fn.Field == nil {
			return ir.NoTemp, kindInvalid, false, false, false
		}
		qt := &ast.QualifiedType{Module: mod.Name, Member: &ast.SimpleType{Name: fn.Field.Name}}
		if _, isRefinement := bl.g.qualifiedRefinementKind(qt); !isRefinement {
			return ir.NoTemp, kindInvalid, false, false, false
		}
	default:
		return ir.NoTemp, kindInvalid, false, false, false
	}
	v, k, mobile, ok = bl.lower(t.Args[0])
	return v, k, mobile, ok, true
}

// uncheckedRefinement lowers the body of a refinement's `unchecked`: a
// distinct refinement's value is the base value itself, and a struct
// refinement is built from the record of its fields as its call form
// builds it.
func (bl *irScalarBuilder) uncheckedRefinement(t *ast.UncheckedRefinement) (ir.Temp, kind, bool, bool) {
	if _, isDistinct := bl.g.refinementDecl(t.Refinement); isDistinct {
		return bl.lower(t.Value)
	}
	call := &ast.Call{Func: &ast.TypeIdent{Name: t.Refinement, Line: t.Line, Col: t.Col}, Args: []ast.Node{t.Value}, Line: t.Line, Col: t.Col}
	return bl.structCallForm(call, call.Func.(*ast.TypeIdent))
}

// Refinement types (spec §4 *Refinement types*; analysis/refinement.go).
//
// # A distinct refinement is erased
//
// `type Port Int when ...` introduces a type the checker keeps apart, and no
// representation: a Port IS an Int at run time. So the builder has no def
// for it, as it has none for a `typealias`: an annotation naming it
// (refinementKind) and a type the checker solved to it (project's
// DistinctType arm) are its base's kind, every conversion up its chain of
// parents costs nothing, and a literal checked as a Port is the Int
// constant. Its call form `Port(8080)`, its `unchecked` and its
// destructuring `Port(n) = port` are the value itself. A refinement
// implements no interface (the checker refuses an impl), so no dispatch
// table can confuse it with its base.
//
// Its generated functions, `try_from` and `unchecked`
// (analysis/refinement_synthesis.go), are an inherent block with no
// receiver kind of its own, an owner block reached by the refinement's name
// as an interface's inherent block is (ownerimpl.go).
//
// # A struct refinement is a struct
//
// `struct Span ... end when ...` is an ordinary struct; only its
// construction is checked. Its `unchecked` builds it from the record of its
// fields, as the call form `Span({...})` does.
//
// # Literals are checked at compile time
//
// Each literal the checker typed as a refinement
// (analysis.FileAnalysis.RefinedLiterals) becomes a RefinementSite: the
// literal, and the `try_from` of each refinement on its chain by linkage
// name, which vmhost calls on the literal before the program runs.

// refinementDecl answers the TypeDef that declares the distinct refinement
// name resolves to in this file's scope, when it does.
func (g *gen) refinementDecl(name string) (*analysis.Symbol, bool) {
	sym := resolvedTypeSymbol(g.fa, name)
	if sym == nil {
		return nil, false
	}
	if dt, ok := sym.Type.(*analysis.DistinctType); ok && dt.Rule != "" {
		return sym, true
	}
	return nil, false
}

// refinementKind is the kind an annotation naming a distinct refinement
// stands for, its base's, reporting whether the name was one.
func (g *gen) refinementKind(name string) (kind, bool) {
	sym, ok := g.refinementDecl(name)
	if !ok {
		return kindInvalid, false
	}
	return g.project(sym.Type), true
}

// qualifiedRefinementKind is refinementKind for `float.NonNegativeFloat`.
func (g *gen) qualifiedRefinementKind(t *ast.QualifiedType) (kind, bool) {
	qualifier, name, ok := qualifiedTypeParts(t)
	if !ok {
		return kindInvalid, false
	}
	sym := resolvedScopeSymbol(g.moduleScope(qualifier), name)
	if sym == nil {
		return kindInvalid, false
	}
	if dt, isDistinct := sym.Type.(*analysis.DistinctType); isDistinct && dt.Rule != "" {
		return g.project(dt), true
	}
	return kindInvalid, false
}

// refinementBaseKind is the kind of what the refinement name's values are
// built from (ast.RefinementBaseType): a distinct refinement's base, or the
// record of a struct refinement's fields.
func (g *gen) refinementBaseKind(t *ast.RefinementBaseType) kind {
	if k, ok := g.refinementKind(t.Refinement); ok {
		return k
	}
	sym := resolvedTypeSymbol(g.fa, t.Refinement)
	if sym == nil {
		return kindInvalid
	}
	st, ok := sym.Type.(*analysis.StructType)
	if !ok || st.Rule == "" {
		return kindInvalid
	}
	return g.project(&analysis.AnonStructType{Fields: st.Fields})
}

// isDistinctRefinementDecl reports whether n declares a distinct
// refinement, which the builder gives no def.
func isDistinctRefinementDecl(n ast.Node) bool {
	td, ok := n.(*ast.TypeDef)
	return ok && td.Rule != nil && td.InnerTypeExpr != nil
}
