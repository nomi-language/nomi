package lsp

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/completion"
	"github.com/nomi-language/nomi/internal/format"
	"github.com/nomi-language/nomi/internal/textpos"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// "Generate function" answers the checker's error for a call of a function
// that does not exist:
//
//   - `foo(a, b)`, an undefined name (analysis.UndefinedVariableCode):
//     `fn foo(...)` after the top-level declaration that makes the call;
//   - `Type.foo(x)` on a struct or enum the file declares, a member the
//     type lacks (analysis.NoTypeMemberCode): the function at the end of
//     the type's inherent
//     `impl Type` block, or in a new block after the declaration that makes
//     the call when the type has none.
//
// A parameter is named for its argument when the argument is a plain name
// or a named argument, `argN` (its 1-based position) otherwise; its type is
// the argument's type. A piped value is the argument it fills. The return
// type is the type the checker expected of the call. A call whose value is
// discarded (a statement before the block's last) returns Unit and the
// signature names none. With no expected type, or an argument whose type
// the checker did not solve, no function is offered: Nomi does not infer a
// signature, so a guessed one would fail somewhere else. The body is the
// fill placeholder.
//
// The fix reads the error from the analysis rather than from the request's
// diagnostics, and is offered while the range is inside the call: the
// checker's error is a point at the callee's name, which a client that
// sends only the diagnostics under the cursor leaves out once the cursor is
// past the name's first character. The request's diagnostic at that point,
// when it sent one, is the one the fix names.

// generateFunctions returns a fix for each undefined call under the range,
// with the diagnostic of diags that reports it.
func (r *refactorRequest) generateFunctions(diags []protocol.Diagnostic) []offer {
	var out []offer
	for _, e := range r.fa.TypeErrors {
		if e.File != "" {
			continue
		}
		title, edited, ok := r.generateFunction(e)
		if !ok {
			continue
		}
		a := offer{title: title, edited: edited}
		for _, d := range diags {
			if reported(r.lines, d, e.Line, e.Col, e.Message) {
				a.diags = append(a.diags, d)
			}
		}
		out = append(out, a)
	}
	return out
}

// isFunctionName reports whether name is one a function can have: it
// starts with a lowercase letter or `_`, where `Type.Name(x)` names a
// variant.
func isFunctionName(name string) bool {
	return name != "" && (name[0] == '_' || name[0] >= 'a' && name[0] <= 'z')
}

// generateFunction is the fix for e, when e is an undefined name or a
// member a type lacks and the name is called.
func (r *refactorRequest) generateFunction(e analysis.TypeError) (string, string, bool) {
	switch e.Code {
	case analysis.UndefinedVariableCode:
		name := e.Args[0]
		for _, n := range r.all {
			id, ok := n.(*ast.Ident)
			if !ok || id.Name != name || id.Line != e.Line || id.Col != e.Col {
				continue
			}
			call, ok := r.parent[id].(*ast.Call)
			if !ok || call.Func != id || !r.contains(call) {
				return "", "", false
			}
			sig, ok := r.signature(name, call)
			if !ok {
				return "", "", false
			}
			at, ok := r.declEnd()
			if !ok {
				return "", "", false
			}
			// The function is declared at the file's top level.
			text := "\n\n" + sig + "\n" + strings.Repeat(" ", format.IndentWidth) + r.placeholderAt(0, 0, sig) + "\nend"
			return fmt.Sprintf("Generate function '%s'", name), r.replace(at, at, text), true
		}
	case analysis.NoTypeMemberCode:
		typeName, member := e.Args[0], e.Args[1]
		if !isFunctionName(member) {
			return "", "", false
		}
		for _, n := range r.all {
			fa, ok := n.(*ast.FieldAccess)
			if !ok || fa.Field == nil || fa.Field.Name != member || fa.Field.Line != e.Line || fa.Field.Col != e.Col {
				continue
			}
			if calleeObject(fa.Object) != typeName || !r.declaresPlainType(typeName) {
				return "", "", false
			}
			call, ok := r.parent[fa].(*ast.Call)
			if !ok || call.Func != fa || !r.contains(call) {
				return "", "", false
			}
			sig, ok := r.signature(member, call)
			if !ok {
				return "", "", false
			}
			title := fmt.Sprintf("Generate function '%s.%s'", typeName, member)
			edited, ok := r.addToInherentImpl(typeName, sig)
			return title, edited, ok
		}
	}
	return "", "", false
}

// signature is `fn name(params) -> Ret` for call.
func (r *refactorRequest) signature(name string, call *ast.Call) (string, bool) {
	args := append([]ast.Node(nil), call.Args...)
	site := ast.Node(call)
	if pipe, ok := r.parent[call].(*ast.Binary); ok && pipe.Op == "|>" && pipe.Right == call {
		site = pipe
		at := -1
		for i, a := range args {
			if hasPlaceholderArg(a) {
				at = i
			}
		}
		if at < 0 {
			args = append([]ast.Node{pipe.Left}, args...)
		} else if named, ok := args[at].(*ast.NamedArg); ok {
			na := *named
			na.Value = pipe.Left
			args[at] = &na
		} else {
			args[at] = pipe.Left
		}
	}
	used := map[string]bool{}
	params := make([]string, len(args))
	for i, a := range args {
		pname := ""
		value := a
		switch v := a.(type) {
		case *ast.Placeholder:
			return "", false
		case *ast.NamedArg:
			if _, ok := v.Value.(*ast.Placeholder); ok {
				return "", false
			}
			pname, value = v.Name, v.Value
		case *ast.Ident:
			pname = strings.TrimLeft(v.Name, "_")
		}
		if pname == "" || used[pname] || !completion.IsPlainIdent(pname) {
			pname = fmt.Sprintf("arg%d", i+1)
		}
		used[pname] = true
		t := typeText(r.fa.ExprTypes[value])
		if t == "" {
			// The checker leaves a piped call's arguments unchecked when
			// the callee is undefined; a literal says its own type.
			t = literalType(value)
		}
		if t == "" {
			return "", false
		}
		params[i] = pname + ": " + t
	}
	sig := "fn " + name + "(" + strings.Join(params, ", ") + ")"
	if t := typeText(r.fa.ExpectedTypes[site]); t != "" {
		if t != "Unit" {
			sig += " -> " + t
		}
		return sig, true
	}
	if !r.discarded(site) {
		return "", false
	}
	return sig, true
}

// literalType is the type a scalar literal has wherever it stands, or "".
func literalType(n ast.Node) string {
	switch v := n.(type) {
	case *ast.StringLit, *ast.StringInterp:
		return "String"
	case *ast.IntLit:
		return "Int"
	case *ast.FloatLit:
		return "Float"
	case *ast.TypeIdent:
		if v.Name == "True" || v.Name == "False" {
			return "Bool"
		}
	}
	return ""
}

// discarded reports whether n is a statement whose value nothing reads: an
// expression statement before its block's last.
func (r *refactorRequest) discarded(n ast.Node) bool {
	stmt, block := r.statementOf(n)
	if stmt == nil {
		return false
	}
	if es, ok := stmt.(*ast.ExprStmt); ok {
		if es.Expr != n {
			return false
		}
	} else if stmt != n {
		return false
	}
	return block.Stmts[len(block.Stmts)-1] != stmt
}

// declEnd is the offset just past the `end` of the top-level declaration
// under the range.
func (r *refactorRequest) declEnd() (int, bool) {
	line, col := 0, 0
	switch d := r.decl.(type) {
	case *ast.FuncDef:
		line, col = d.Body.EndLine, d.Body.EndCol
	case *ast.ImplBlock:
		line, col = d.EndLine, d.EndCol
	case *ast.TestDecl:
		line, col = d.Body.EndLine, d.Body.EndCol
	}
	if line <= 0 {
		return 0, false
	}
	off := textpos.Offset(r.offs, line, col)
	if !strings.HasPrefix(r.content[off:], "end") {
		return 0, false
	}
	return off + len("end"), true
}

// declaresPlainType reports whether the file declares a struct or enum
// named name with no type parameters.
func (r *refactorRequest) declaresPlainType(name string) bool {
	for _, n := range r.nodes {
		switch d := n.(type) {
		case *ast.StructDef:
			if d.Name == name {
				return len(d.TypeParams) == 0
			}
		case *ast.EnumDef:
			if d.Name == name {
				return len(d.TypeParams) == 0
			}
		}
	}
	return false
}

// addToInherentImpl writes sig with a placeholder body at the end of the
// file's `impl typeName` block, or in a new block after the declaration
// under the range.
func (r *refactorRequest) addToInherentImpl(typeName, sig string) (string, bool) {
	indent := strings.Repeat(" ", format.IndentWidth)
	fn := indent + sig + "\n" + indent + indent + r.placeholderAt(0, 0, sig) + "\n" + indent + "end"
	for _, n := range r.nodes {
		impl, ok := n.(*ast.ImplBlock)
		if !ok || impl.Interface != nil || completion.ReceiverBaseName(impl.Receiver) != typeName || impl.EndLine <= 0 {
			continue
		}
		closeOff := textpos.Offset(r.offs, impl.EndLine, impl.EndCol)
		if !strings.HasPrefix(r.content[closeOff:], "end") {
			return "", false
		}
		lineStart := r.lineStart(closeOff)
		if strings.TrimSpace(r.content[lineStart:closeOff]) != "" {
			// `impl T end` on one line.
			at := closeOff
			for at > 0 && (r.content[at-1] == ' ' || r.content[at-1] == '\t') {
				at--
			}
			return r.replace(at, closeOff, "\n"+fn+"\n"), true
		}
		sep := ""
		if len(impl.Items) > 0 {
			sep = "\n"
		}
		return r.replace(lineStart, lineStart, sep+fn+"\n"), true
	}
	at, ok := r.declEnd()
	if !ok {
		return "", false
	}
	return r.replace(at, at, "\n\nimpl "+typeName+"\n"+fn+"\nend"), true
}

// typeText is t as source, or "" when t is unknown or not fully solved.
func typeText(t analysis.Type) string {
	t = analysis.ResolveTypeVar(t)
	if t == nil {
		return ""
	}
	s := t.String()
	if s == "" || strings.ContainsAny(s, "?'") || strings.Contains(s, "unknown") || strings.Contains(s, "<invalid>") {
		return ""
	}
	return s
}
