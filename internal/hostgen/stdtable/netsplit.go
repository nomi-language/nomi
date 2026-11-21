package stdtable

import (
	"bytes"
	"fmt"
	"go/ast"
	"go/format"
	"go/parser"
	"go/printer"
	"go/token"
	"sort"
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/stdlibbindings"
)

// NetworkPackage is the adapter package whose functions need the network:
// net/http, crypto/tls and net's sockets. Every adapter that calls into it
// is built only into a runner with the network (NetworkTag unset), so a
// program that never reaches one runs on a runner that links none of them.
const NetworkPackage = "github.com/nomi-language/nomi/internal/stdhttp"

// NetworkTag is the build tag that leaves the network out: a runner built
// with it answers each network crossing with an error instead of linking
// NetworkPackage. Untagged builds, `nomi` itself among them, have it.
const NetworkTag = "nomi_nonet"

// Files is the generated adapter package's source, by file name.
type Files map[string][]byte

// GenerateFiles is Generate's source split three ways: adapters_gen.go,
// every adapter that does not call NetworkPackage plus NetworkNames,
// Pure, Unbounded and Held (the rows internal/stdlibbindings marks so) and
// Known (whether a row answers a crossing);
// adapters_net_gen.go, the ones that do, built without NetworkTag; and
// adapters_nonet_gen.go, an error-answering stub for each of those, built
// with it. Bind names every adapter in both builds, so the two runners
// answer the same crossings and differ only in what the network ones do.
// The same step writes internal/effects's list of std names
// (StdNamesFile, stdNamesSource), by its path from internal/stdlibadapters.
func GenerateFiles() (Files, error) {
	src, err := Generate()
	if err != nil {
		return nil, err
	}
	files, err := splitNetwork(src)
	if err != nil {
		return nil, err
	}
	if files[StdNamesFile], err = stdNamesSource(); err != nil {
		return nil, err
	}
	return files, nil
}

func splitNetwork(src []byte) (Files, error) {
	fset := token.NewFileSet()
	f, err := parser.ParseFile(fset, "adapters_gen.go", src, parser.ParseComments)
	if err != nil {
		return nil, fmt.Errorf("stdtable: parsing the generated source: %w", err)
	}
	netAlias := ""
	for _, imp := range f.Imports {
		if path, _ := strconv.Unquote(imp.Path.Value); path == NetworkPackage {
			netAlias = NetworkPackage[strings.LastIndex(NetworkPackage, "/")+1:]
			if imp.Name != nil {
				netAlias = imp.Name.Name
			}
		}
	}
	if netAlias == "" {
		return nil, fmt.Errorf("stdtable: the generated source does not import %s", NetworkPackage)
	}

	var keep, moved []ast.Decl
	movedFns := map[string]bool{}
	for _, d := range f.Decls {
		if !callsPackage(d, netAlias) {
			keep = append(keep, d)
			continue
		}
		fd, ok := d.(*ast.FuncDecl)
		if !ok || fd.Recv == nil {
			return nil, fmt.Errorf("stdtable: a declaration other than an adapter method calls %s at %s", netAlias, fset.Position(d.Pos()))
		}
		moved = append(moved, d)
		movedFns[fd.Name.Name] = true
	}
	names := networkNames(f, movedFns)
	if len(names) != len(movedFns) {
		return nil, fmt.Errorf("stdtable: %d network adapters, but Bind and its rows name %d of them", len(movedFns), len(names))
	}

	header := leadingComment(src)
	main, err := renderFile(fset, f.Comments, header, "", f.Name.Name, f.Imports, keep, netAlias)
	if err != nil {
		return nil, err
	}
	main = append(main, networkNamesFunc(names)...)
	main = append(main, pureFunc(stdlibbindings.Pure())...)
	main = append(main, unboundedFunc(stdlibbindings.Unbounded())...)
	main = append(main, heldFunc(stdlibbindings.Held())...)
	main = append(main, knownFunc()...)
	if main, err = format.Source(main); err != nil {
		return nil, fmt.Errorf("stdtable: formatting adapters_gen.go: %w", err)
	}
	net, err := renderFile(fset, f.Comments, header, "!"+NetworkTag, f.Name.Name, f.Imports, moved, "")
	if err != nil {
		return nil, err
	}
	net = append(net, []byte("\n// HasNetwork reports whether this build answers the network crossings\n"+
		"// (NetworkNames) with their adapters: false in a build with the "+NetworkTag+" tag.\n"+
		"const HasNetwork = true\n")...)
	if net, err = format.Source(net); err != nil {
		return nil, fmt.Errorf("stdtable: formatting adapters_net_gen.go: %w", err)
	}
	nonet, err := stubFile(fset, header, f.Name.Name, moved)
	if err != nil {
		return nil, err
	}
	return Files{
		"adapters_gen.go":       main,
		"adapters_net_gen.go":   net,
		"adapters_nonet_gen.go": nonet,
	}, nil
}

// callsPackage reports whether d names anything of the package imported as
// alias.
func callsPackage(d ast.Decl, alias string) bool {
	found := false
	ast.Inspect(d, func(n ast.Node) bool {
		if s, ok := n.(*ast.SelectorExpr); ok {
			if id, ok := s.X.(*ast.Ident); ok && id.Name == alias {
				found = true
			}
		}
		return !found
	})
	return found
}

// networkNames is the crossing names that land on a method in fns,
// sorted: a boxed adapter Bind puts in its table (`funcs["name"] =
// b.fnN`), or a register form a row lists (`{Key: "name", Fn:
// (*bound).fnNRegs, ...}`).
func networkNames(f *ast.File, fns map[string]bool) []string {
	var out []string
	add := func(key ast.Expr, method *ast.SelectorExpr) {
		lit, isLit := key.(*ast.BasicLit)
		if !isLit || method == nil || !fns[method.Sel.Name] {
			return
		}
		if name, err := strconv.Unquote(lit.Value); err == nil {
			out = append(out, name)
		}
	}
	ast.Inspect(f, func(n ast.Node) bool {
		switch n := n.(type) {
		case *ast.AssignStmt:
			if ix, ok := n.Lhs[0].(*ast.IndexExpr); ok && len(n.Rhs) == 1 {
				sel, _ := n.Rhs[0].(*ast.SelectorExpr)
				add(ix.Index, sel)
			}
		case *ast.CompositeLit:
			var key ast.Expr
			var fn *ast.SelectorExpr
			for _, e := range n.Elts {
				kv, ok := e.(*ast.KeyValueExpr)
				if !ok {
					continue
				}
				switch id, _ := kv.Key.(*ast.Ident); {
				case id == nil:
				case id.Name == "Key":
					key = kv.Value
				case id.Name == "Fn":
					fn, _ = kv.Value.(*ast.SelectorExpr)
				}
			}
			if key != nil {
				add(key, fn)
			}
		}
		return true
	})
	sort.Strings(out)
	return out
}

func networkNamesFunc(names []string) []byte {
	var b bytes.Buffer
	b.WriteString("\n// NetworkNames is every crossing whose adapter calls " + NetworkPackage + ",\n" +
		"// sorted: what a runner built with the " + NetworkTag + " tag answers with an error.\n" +
		"// `nomi build` picks the runner without the network for a program that\n" +
		"// reaches none of them.\nfunc NetworkNames() []string {\n\treturn []string{\n")
	for _, n := range names {
		fmt.Fprintf(&b, "\t\t%q,\n", n)
	}
	b.WriteString("\t}\n}\n")
	return b.Bytes()
}

// pureFunc is Pure, which answers the rows marked Pure from a table built
// into the binary rather than from internal/stdlibbindings, which the
// runners do not link.
func pureFunc(pure map[string]bool) []byte {
	return markFunc(pure, "pure", "Pure",
		"// Pure reports whether the crossing name lands on an adapter whose row is\n"+
			"// marked Pure: one that computes its answer from its operands alone and\n"+
			"// acts on nothing outside the machine (stdlibbindings.Binding.Pure).\n")
}

// unboundedFunc is Unbounded, which answers the rows marked Unbounded as
// pureFunc answers Pure.
func unboundedFunc(unbounded map[string]bool) []byte {
	return markFunc(unbounded, "unbounded", "Unbounded",
		"// Unbounded reports whether the crossing name lands on an adapter whose\n"+
			"// row is marked Unbounded: a pure function whose one call's cost grows\n"+
			"// with an operand's value (stdlibbindings.Binding.Unbounded).\n")
}

// heldFunc is Held, which answers the rows marked Held as pureFunc answers
// Pure.
func heldFunc(held map[string]bool) []byte {
	return markFunc(held, "held", "Held",
		"// Held reports whether the crossing name lands on an adapter whose row\n"+
			"// is marked Held: one that acts only through a value its operand already\n"+
			"// holds, which an effects list names where the value was made\n"+
			"// (stdlibbindings.Binding.Held).\n")
}

// markFunc is the function fn, documented by doc, answering whether a
// crossing's row carries a mark, from the table named table of the rows
// in marked.
func markFunc(marked map[string]bool, table, fn, doc string) []byte {
	names := make([]string, 0, len(marked))
	for n := range marked {
		names = append(names, n)
	}
	sort.Strings(names)
	var b bytes.Buffer
	fmt.Fprintf(&b, "\n// %s is every crossing whose row in internal/stdlibbindings is marked\n"+
		"// %s, sorted.\nvar %s = map[string]bool{\n", table, fn, table)
	for _, n := range names {
		fmt.Fprintf(&b, "\t%q: true,\n", n)
	}
	fmt.Fprintf(&b, "}\n\n%sfunc %s(name string) bool { return %s[name] }\n", doc, fn, table)
	return b.Bytes()
}

// knownFunc is Known, which answers whether a row adapts a crossing from
// the list Names already holds, as a set built once.
func knownFunc() []byte {
	return []byte("\n// known is every crossing Names lists, as a set.\n" +
		"var known = func() map[string]bool {\n" +
		"\tm := map[string]bool{}\n" +
		"\tfor _, n := range Names() {\n\t\tm[n] = true\n\t}\n" +
		"\treturn m\n}()\n\n" +
		"// Known reports whether the crossing name lands on an adapter: whether a\n" +
		"// row in internal/stdlibbindings answers it.\n" +
		"func Known(name string) bool { return known[name] }\n")
}

// leadingComment is the generated file's comment block before `package`.
func leadingComment(src []byte) string {
	i := bytes.Index(src, []byte("\npackage "))
	if i < 0 {
		return ""
	}
	return string(src[:i+1])
}

// renderFile writes decls as one file of package pkg under header, with
// constraint as its build line when set, importing only what decls use.
// drop names an import alias never kept.
func renderFile(fset *token.FileSet, comments []*ast.CommentGroup, header, constraint, pkg string, imports []*ast.ImportSpec, decls []ast.Decl, drop string) ([]byte, error) {
	var body bytes.Buffer
	cfg := printer.Config{Mode: printer.UseSpaces | printer.TabIndent, Tabwidth: 8}
	for _, d := range decls {
		if gd, ok := d.(*ast.GenDecl); ok && gd.Tok == token.IMPORT {
			continue
		}
		body.WriteString("\n")
		if err := cfg.Fprint(&body, fset, &printer.CommentedNode{Node: d, Comments: comments}); err != nil {
			return nil, fmt.Errorf("stdtable: printing a declaration: %w", err)
		}
		body.WriteString("\n")
	}
	used := usedAliases(decls)
	var out bytes.Buffer
	if constraint != "" {
		out.WriteString("//go:build " + constraint + "\n\n")
	}
	out.WriteString(header)
	out.WriteString("\npackage " + pkg + "\n\nimport (\n")
	for _, imp := range imports {
		path, _ := strconv.Unquote(imp.Path.Value)
		alias := path[strings.LastIndex(path, "/")+1:]
		if imp.Name != nil {
			alias = imp.Name.Name
		}
		if alias == drop || !used[alias] {
			continue
		}
		if imp.Name != nil {
			out.WriteString("\t" + imp.Name.Name + " " + imp.Path.Value + "\n")
		} else {
			out.WriteString("\t" + imp.Path.Value + "\n")
		}
	}
	out.WriteString(")\n")
	out.Write(body.Bytes())
	formatted, err := format.Source(out.Bytes())
	if err != nil {
		return nil, fmt.Errorf("stdtable: formatting a split file: %w", err)
	}
	return formatted, nil
}

// usedAliases is every package alias a selector in decls names.
func usedAliases(decls []ast.Decl) map[string]bool {
	used := map[string]bool{}
	for _, d := range decls {
		ast.Inspect(d, func(n ast.Node) bool {
			if s, ok := n.(*ast.SelectorExpr); ok {
				if id, ok := s.X.(*ast.Ident); ok && id.Obj == nil {
					used[id.Name] = true
				}
			}
			return true
		})
	}
	return used
}

// stubFile is the NetworkTag build's answer for each moved adapter: the
// same method, answering errNoNetwork.
func stubFile(fset *token.FileSet, header, pkg string, moved []ast.Decl) ([]byte, error) {
	var out bytes.Buffer
	out.WriteString("//go:build " + NetworkTag + "\n\n")
	out.WriteString(header)
	// A register form's stub names hostadapt.Slots.
	hostadapt := ""
	for _, d := range moved {
		if isRegForm(d.(*ast.FuncDecl)) {
			hostadapt = "\t\"github.com/nomi-language/nomi/hostadapt\"\n"
		}
	}
	out.WriteString("\npackage " + pkg + "\n\nimport (\n\t\"errors\"\n\n" + hostadapt + "\t\"github.com/nomi-language/nomi/rt\"\n)\n\n")
	out.WriteString("// errNoNetwork is every network crossing's answer in a runner built\n" +
		"// with the " + NetworkTag + " tag. `nomi build` gives a program that reaches one\n" +
		"// the runner with the network, so a program meets this only on a\n" +
		"// runner chosen by hand.\n" +
		"var errNoNetwork = errors.New(\"this nomi-vm was built without the network; build the program with `nomi build`, which picks the runner that has it\")\n\n" +
		"// HasNetwork reports whether this build answers the network crossings\n" +
		"// (NetworkNames) with their adapters: false in a build with the " + NetworkTag + " tag.\n" +
		"const HasNetwork = false\n")
	for _, d := range moved {
		fd := d.(*ast.FuncDecl)
		var sig bytes.Buffer
		if err := printer.Fprint(&sig, fset, &ast.FuncDecl{Recv: fd.Recv, Name: fd.Name, Type: fd.Type}); err != nil {
			return nil, err
		}
		fail := "nil"
		if isRegForm(fd) {
			fail = "false"
		}
		fmt.Fprintf(&out, "\n%s {\n\treturn %s, errNoNetwork\n}\n", sig.String(), fail)
	}
	formatted, err := format.Source(out.Bytes())
	if err != nil {
		return nil, fmt.Errorf("stdtable: formatting adapters_nonet_gen.go: %w", err)
	}
	return formatted, nil
}

// isRegForm reports whether fd is an adapter's register form
// (hostadapt.RegFunc), which answers a bool where the adapter answers an
// rt.Value. A row lists it rather than Bind's table.
func isRegForm(fd *ast.FuncDecl) bool {
	if fd.Type.Results == nil || len(fd.Type.Results.List) == 0 {
		return false
	}
	id, ok := fd.Type.Results.List[0].Type.(*ast.Ident)
	return ok && id.Name == "bool"
}
