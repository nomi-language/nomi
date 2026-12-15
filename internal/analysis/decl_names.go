package analysis

import (
	"strconv"

	"github.com/nomi-language/nomi/internal/ast"
)

// DeclarationNames names each declaration in one file's nodes by its path in
// the file, the part of a declaration name after the file's Origin:
//
//	fn, type, interface, host fn     parse, Invoice, Show
//	an interface method               Show.show
//	an inherent impl member           Invoice.total
//	an interface impl member          impl Display for Invoice.to_string
//	a `once`                          once rates, once Invoice.rates
//	a test                            test "adds two"
//	a declaration inside a body       parse/step, parse/Point
//	a declaration inside a test       test "adds two"/Point
//	one inside an attached test       parse/test/Point
//
// A name depends only on the declaration's own text and the declarations
// that enclose it, never on a position, so editing one body leaves every
// other declaration's name as it was. Two declarations whose paths would
// be equal (a `test` name used twice, two blocks' local `Point`) are told
// apart by a `#2`, `#3` suffix in source order. A lambda has no name.
//
// The IR builder builds linkage names from these (internal/irbuild's
// link.go), and objects encoded apart link by them.
func DeclarationNames(nodes []ast.Node) map[ast.Node]string {
	n := &declNamer{out: map[ast.Node]string{}, used: map[string]int{}}
	for _, node := range nodes {
		n.top(node)
	}
	return n.out
}

type declNamer struct {
	out  map[ast.Node]string
	used map[string]int
}

func (n *declNamer) name(node ast.Node, path string) string {
	n.used[path]++
	if c := n.used[path]; c > 1 {
		path += "#" + strconv.Itoa(c)
	}
	n.out[node] = path
	return path
}

func (n *declNamer) top(node ast.Node) {
	switch d := node.(type) {
	case *ast.FuncDef:
		n.body(d.Body, n.decl(d, d.Name))
	case *ast.ExternFunc:
		n.decl(d, d.Name)
	case *ast.StructDef:
		n.decl(d, d.Name)
	case *ast.EnumDef:
		n.decl(d, d.Name)
	case *ast.TypeDef:
		n.decl(d, d.Name)
	case *ast.TypeAlias:
		n.decl(d, d.Name)
	case *ast.ExternType:
		n.decl(d, d.Name)
	case *ast.InterfaceDef:
		iface := n.decl(d, d.Name)
		for i := range d.Methods {
			m := &d.Methods[i]
			n.name(m, iface+"."+m.Name)
			if b, ok := m.Body.(*ast.Block); ok {
				n.body(b, iface+"."+m.Name)
			}
		}
	case *ast.OnceBinding:
		n.decl(d, "once "+d.Name)
	case *ast.TestDecl:
		n.inside(d, n.name(d, "test "+strconv.Quote(d.Name)))
	case *ast.ImplConformance:
		n.attached(d, implOwner(d.Interface, d.Receiver))
	case *ast.ImplBlock:
		owner := implOwner(d.Interface, d.Receiver)
		n.decl(d, owner)
		for _, item := range d.Items {
			switch it := item.(type) {
			case *ast.FuncDef:
				n.body(it.Body, n.decl(it, owner+"."+it.Name))
			case *ast.ExternFunc:
				n.decl(it, owner+"."+it.Name)
			case *ast.OnceBinding:
				n.decl(it, "once "+owner+"."+it.Name)
			}
		}
	}
}

// decl names node path, and the declarations in its attached tests
// (attached), and answers the name.
func (n *declNamer) decl(node ast.Node, path string) string {
	path = n.name(node, path)
	n.attached(node, path)
	return path
}

// attached names the declarations inside the attached tests of the
// declaration at path, under path/test: `test` is a keyword, so no
// declaration in the body has that path.
func (n *declNamer) attached(node ast.Node, path string) {
	tests := ast.AttachedTestsOf(node)
	for i := range tests {
		n.body(tests[i].Body, path+"/test")
	}
}

func implOwner(iface, recv ast.TypeExpr) string {
	owner := typeExprText(recv)
	if iface != nil {
		owner = "impl " + typeExprText(iface) + " for " + owner
	}
	return owner
}

// body names the functions and types declared inside a body, under the
// enclosing declaration's path.
func (n *declNamer) body(b *ast.Block, parent string) {
	if b != nil {
		n.inside(b, parent)
	}
}

// inside names the functions and types declared anywhere under root, a
// body or a test (its group's setup and nested tests included), under
// parent.
func (n *declNamer) inside(root ast.Node, parent string) {
	ast.Inspect(root, func(m ast.Node) bool {
		switch d := m.(type) {
		case *ast.FuncDef:
			n.body(d.Body, n.name(d, parent+"/"+d.Name))
			return false
		case *ast.StructDef:
			n.name(d, parent+"/"+d.Name)
		case *ast.EnumDef:
			n.name(d, parent+"/"+d.Name)
		case *ast.TypeDef:
			n.name(d, parent+"/"+d.Name)
		case *ast.ImplBlock:
			owner := parent + "/" + implOwner(d.Interface, d.Receiver)
			n.name(d, owner)
			for _, item := range d.Items {
				if fd, ok := item.(*ast.FuncDef); ok {
					n.body(fd.Body, n.name(fd, owner+"."+fd.Name))
				}
			}
			return false
		}
		return true
	})
}

func typeExprText(te ast.TypeExpr) string {
	if te == nil {
		return "_"
	}
	return te.TypeString()
}
