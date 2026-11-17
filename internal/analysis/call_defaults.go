package analysis

import "github.com/nomi-language/nomi/internal/ast"

// DefaultedCall is what fills the parameters a call leaves out
// (FileAnalysis.CallDefaults, made with the call's placement,
// recordPlacement), or a function value's call fills
// (FileAnalysis.DefaultedRefs): the declaration whose defaults they take,
// and which slots.
type DefaultedCall struct {
	// Decl is the declaration whose parameter list holds the defaults: a
	// `fn` (*ast.FuncDef), a `host fn` (*ast.ExternFunc) or an interface
	// function (*ast.InterfaceMethod). A call of an interface function the
	// checker resolved to an impl (DispatchImpl) takes the impl
	// function's, which an inherited default shares with the interface.
	Decl ast.Node
	// Params is Decl's parameter list; a slot's default is
	// Params[slot].Default, an expression of the declaring file.
	Params []ast.Param
	// File is the path of the file that declares Decl, "" for the stdlib
	// and a file with no path.
	File string
	// Slots are the parameters filled from their defaults, ascending.
	Slots []int
	// Ref, for a call through a local name that copies a declared
	// function (`g = parse` then `g("1")`, calleeCopiesADeclaration), is
	// the expression the copy was made from (`parse`): the call goes
	// through the function that name is, which fills the slots. Nil for a
	// call of the declaration by name.
	Ref ast.Node
}

// recordDefaultedRef notes that node, a declared function named as a value
// where a function of its first n parameters is expected
// (defaultFilledFuncValue), is that shorter function, whose call fills the
// rest from their defaults.
func (c *checker) recordDefaultedRef(node ast.Node, n int) {
	if na, ok := node.(*ast.NamedArg); ok {
		node = na.Value
	}
	node = ungroupExpr(node)
	sym, ok := c.callFuncSym(node)
	if !ok || sym == nil {
		return
	}
	var decl []ast.Param
	switch d := sym.Node.(type) {
	case *ast.FuncDef:
		decl = d.Params
	case *ast.ExternFunc:
		decl = d.Params
	case *ast.InterfaceMethod:
		decl = d.Params
	default:
		return
	}
	var slots []int
	for i := n; i < len(decl); i++ {
		slots = append(slots, i)
	}
	if len(slots) == 0 {
		return
	}
	if c.fa.DefaultedRefs == nil {
		c.fa.DefaultedRefs = map[ast.Node]*DefaultedCall{}
	}
	c.fa.DefaultedRefs[node] = &DefaultedCall{Decl: sym.Node, Params: decl, File: sym.SourceFile, Slots: slots}
}

// settleCallDefaults points each recorded call of an interface function
// that the checker resolved to an impl (DispatchImpl) at the impl
// function's parameters, once every body is checked and the dispatch
// records are final: the call fills its omitted parameters from the
// function it reaches. An impl function without a default at a recorded
// slot keeps the interface's.
func (c *checker) settleCallDefaults() {
	for call, rec := range c.fa.CallDefaults {
		if _, iface := rec.Decl.(*ast.InterfaceMethod); !iface || rec.Ref != nil {
			continue
		}
		pos, named := calleeKey(call.Func)
		if !named {
			continue
		}
		ref := c.fa.References[pos]
		if ref == nil {
			continue
		}
		fd, ok := ref.DispatchImpl.(*ast.FuncDef)
		if !ok || len(fd.Params) != len(rec.Params) {
			continue
		}
		own := true
		for _, s := range rec.Slots {
			own = own && fd.Params[s].Default != nil
		}
		if !own {
			continue
		}
		rec.Decl, rec.Params = fd, fd.Params
		if p := c.fa.Program(); p != nil {
			if declaring := p.ScopedFunctionFiles[fd]; declaring != nil {
				rec.File = declaring.FilePath
			}
		}
	}
}
