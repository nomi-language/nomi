package analysis

import (
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// The functions the compiler calls to run an extension.
//
// An extension's impls are on a type its file may keep private, so what
// calls them must be in that file. When the compiler builds an extension
// module to run it (frontend.Config.ExtensionDrivers), each `extension name:
// Type` declaration of the entry gains hidden functions, named `name$part`,
// which no source can write or call:
//
//   - name$declaration builds a Declaration from values the compiler
//     passes (a Maybe field as a flag and a value, the body's parts one by
//     one);
//   - name$request and name$expand call Type's `Extension` impl, with the
//     configuration's JSON text decoded;
//   - name$check_all calls its `ProgramCheck` impl, and name$hover,
//     name$definition, name$complete and name$actions its `Navigation`
//     impl, when the file implements them.
//
// The driver reaches std/extension through a hidden import of its own.

// ExtensionDriverName is the hidden function that runs part of the
// extension name.
func ExtensionDriverName(name, part string) string { return name + "$" + part }

const extensionDriverImports = `import std/extension as ext__
`

const extensionDriverTemplate = `fn NAME__declaration(keyword: String, name: String, public: Bool, params: List<ext__.Param>, has_result: Bool, result: ext__.TypeText, has_body: Bool, body_text: String, body_span: ext__.Span, start_line: Int, start_col: Int, indent_col: Int, has_tag: Bool, tag: String, doc: String, file: String, span: ext__.Span) -> ext__.Declaration {
    body = #ext__.Body{
        text: body_text,
        span: body_span,
        start_line,
        start_col,
        indent_col,
        tag: if has_tag { Some(tag) } else { None },
    }

    #ext__.Declaration{
        keyword,
        name,
        public,
        params,
        result: if has_result { Some(result) } else { None },
        body: if has_body { Some(body) } else { None },
        doc,
        file,
        span,
    }
}

fn NAME__request(decl: ext__.Declaration, config: String) -> ext__.Request {
    IMPL.request(decl, ext__.config(config))
}

fn NAME__expand(decl: ext__.Declaration, config: String, inputs: List<ext__.Input>, sites: List<ext__.Site>) -> ext__.Expansion {
    IMPL.expand(decl, ext__.config(config), inputs, sites)
}
`

const extensionDriverCheckTemplate = `fn NAME__check_all(decls: List<ext__.Declaration>, config: String, inputs: List<ext__.Input>) -> List<ext__.Diagnostic> {
    IMPL.check_all(decls, ext__.config(config), inputs)
}
`

const extensionDriverNavigationTemplate = `fn NAME__hover(decl: ext__.Declaration, inputs: List<ext__.Input>, line: Int, col: Int) -> Maybe<String> {
    IMPL.hover(decl, inputs, line, col)
}

fn NAME__definition(decl: ext__.Declaration, inputs: List<ext__.Input>, line: Int, col: Int) -> Maybe<ext__.Span> {
    IMPL.definition(decl, inputs, line, col)
}

fn NAME__complete(decl: ext__.Declaration, inputs: List<ext__.Input>, line: Int, col: Int) -> List<ext__.Completion> {
    IMPL.complete(decl, inputs, line, col)
}

fn NAME__actions(decl: ext__.Declaration, inputs: List<ext__.Input>, diagnostic: ext__.Diagnostic) -> List<ext__.Action> {
    IMPL.actions(decl, inputs, diagnostic)
}
`

// extensionDriverAlias is the hidden import's alias.
const extensionDriverAlias = "extension$"

// ExtensionDrivers answers the driver functions of the extension
// declarations among nodes, an entry's nodes, and their hidden import; nil
// when nodes declare no extension.
func ExtensionDrivers(nodes []ast.Node) []ast.Node {
	implements := func(iface, impl string) bool {
		for _, n := range nodes {
			if b, ok := n.(*ast.ImplBlock); ok && b.Interface != nil && TypeExprBaseName(b.Interface) == iface && TypeExprBaseName(b.Receiver) == impl {
				return true
			}
		}
		return false
	}
	var src strings.Builder
	src.WriteString(extensionDriverImports)
	var names []string
	for _, n := range nodes {
		d, ok := n.(*ast.ExtensionDecl)
		if !ok || d.Impl == nil {
			continue
		}
		impl := d.Impl.TypeString()
		text := extensionDriverTemplate
		if implements("ProgramCheck", TypeExprBaseName(d.Impl)) {
			text += extensionDriverCheckTemplate
		}
		if implements("Navigation", TypeExprBaseName(d.Impl)) {
			text += extensionDriverNavigationTemplate
		}
		src.WriteString("\n" + strings.ReplaceAll(strings.ReplaceAll(text, "NAME__", d.Name+"__"), "IMPL", impl))
		names = append(names, d.Name)
	}
	if len(names) == 0 {
		return nil
	}
	driver, err := parser.Parse(lexer.Lex(src.String()))
	if err != nil {
		panic("analysis: an extension driver does not parse: " + err.Error())
	}
	for _, n := range driver {
		ast.Inspect(n, func(m ast.Node) bool {
			switch v := m.(type) {
			case *ast.ImportStmt:
				v.ModuleAlias = &ast.Ident{Name: extensionDriverAlias, Line: v.Line, Col: v.Col}
			case *ast.FuncDef:
				for _, name := range names {
					if part, ok := strings.CutPrefix(v.Name, name+"__"); ok {
						v.Name = ExtensionDriverName(name, part)
					}
				}
			case *ast.FieldAccess:
				if id, ok := v.Object.(*ast.Ident); ok && id.Name == "ext__" {
					id.Name = extensionDriverAlias
				}
			case *ast.QualifiedType:
				if v.Module == "ext__" {
					v.Module = extensionDriverAlias
				}
			}
			return true
		})
	}
	// The drivers are positioned at the slot after the file's last source
	// node, which nothing else of the file takes.
	shiftLines(driver, synthSlot(synthOriginDecl, len(nodes), synthKindExpansion))
	return driver
}
