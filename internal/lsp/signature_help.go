package lsp

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/hoverdoc"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/textpos"
	"strings"

	"github.com/tliron/glsp"
	protocol "github.com/tliron/glsp/protocol_3_16"
)

func (s *Server) textDocumentSignatureHelp(ctx *glsp.Context, params *protocol.SignatureHelpParams) (*protocol.SignatureHelp, error) {
	uri := string(params.TextDocument.URI)
	doc := s.requestDoc(ctx, uri)
	if doc == nil || doc.Analysis == nil {
		return nil, nil
	}

	line := int(params.Position.Line)
	char := int(params.Position.Character)

	// Find the function name and active parameter index from the latest
	// text; the symbol is then looked up by name, so an analysis of an
	// older text serves (rpc.go's requestFreshness).
	funcName, activeParam := findCallContext(doc.Text, line, char)
	if funcName == "" {
		return nil, nil
	}

	// Look up the function symbol.
	sym := doc.Analysis.ModuleScope.Lookup(funcName)

	// Try stdlib owners for qualified calls (e.g., "io.inspect").
	if sym == nil && s.std != nil && strings.Contains(funcName, ".") {
		parts := strings.SplitN(funcName, ".", 2)
		if modScope, ok := s.std.Modules[parts[0]]; ok {
			sym = modScope.Lookup(parts[1])
		}
	}

	if sym == nil {
		return nil, nil
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}

	var sig, doc_ string
	var paramInfos []protocol.ParameterInformation
	// `Pair(1, ‸`: the elements of the tuple a distinct type wraps.
	if sig, paramInfos, doc_ = tupleLiteralSignature(sym); sig == "" {
		sig, paramInfos, doc_ = buildSignatureInfo(sym)
	}
	if sig == "" {
		return nil, nil
	}

	activeSig := protocol.UInteger(0)
	ap := protocol.UInteger(activeParam)

	result := &protocol.SignatureHelp{
		Signatures: []protocol.SignatureInformation{
			{
				Label:      sig,
				Parameters: paramInfos,
			},
		},
		ActiveSignature: &activeSig,
		ActiveParameter: &ap,
	}

	if doc_ != "" {
		result.Signatures[0].Documentation = protocol.MarkupContent{
			Kind:  protocol.MarkupKindMarkdown,
			Value: doc_,
		}
	}

	return result, nil
}

// tupleLiteralSignature is the signature of `Pair(...)` for a distinct
// type over a tuple: `Pair(Int, String)`, one parameter per element.
func tupleLiteralSignature(sym *analysis.Symbol) (string, []protocol.ParameterInformation, string) {
	td, ok := sym.Node.(*ast.TypeDef)
	if !ok {
		return "", nil, ""
	}
	tuple, ok := td.InnerTypeExpr.(*ast.FuncType)
	if !ok || tuple.Return != nil {
		return "", nil, ""
	}
	elems := make([]string, len(tuple.Params))
	infos := make([]protocol.ParameterInformation, len(tuple.Params))
	for i, p := range tuple.Params {
		elems[i] = p.TypeString()
		infos[i] = protocol.ParameterInformation{Label: elems[i]}
	}
	return td.Name + "(" + strings.Join(elems, ", ") + ")", infos, td.Doc
}

// buildSignatureInfo returns the signature label, parameter infos, and doc for a symbol.

func buildSignatureInfo(sym *analysis.Symbol) (string, []protocol.ParameterInformation, string) {
	var params []ast.Param
	var typeParams []ast.TypeParam
	var ret ast.TypeExpr
	var doc string

	switch n := sym.Node.(type) {
	case *ast.FuncDef:
		params = n.Params
		typeParams = n.TypeParams
		ret = n.ReturnTypeExpr
		doc = n.Doc
	case *ast.ExternFunc:
		params = n.Params
		ret = n.ReturnTypeExpr
		doc = n.Doc
	case *ast.InterfaceMethod:
		sig := hoverdoc.RenderInterfaceMethodSig(n)
		var paramInfos []protocol.ParameterInformation
		for _, p := range n.Params {
			typeText := ""
			if p.TypeAnnotation != nil {
				typeText = p.TypeAnnotation.TypeString()
			}
			paramInfos = append(paramInfos, protocol.ParameterInformation{
				Label: hoverdoc.ParamSignature(p, typeText),
			})
		}
		// `n.Doc`, not "": the two arms above return theirs, and an
		// interface method's `///` is written the same way.
		return "fn " + sig, paramInfos, n.Doc
	default:
		return "", nil, ""
	}

	sig := hoverdoc.RenderFuncSigResolvedSelf(sym.Name, typeParams, params, ret, sym.Type, nil, "")

	var paramInfos []protocol.ParameterInformation
	ft, _ := sym.Type.(*analysis.FuncType)
	for i, p := range params {
		typeText := ""
		if p.TypeAnnotation != nil {
			typeText = p.TypeAnnotation.TypeString()
		} else if ft != nil && i < len(ft.Params) && ft.Params[i] != nil && p.Default != nil && p.Destructure == nil {
			// `limit = 10`: the type the checker gave it from its default.
			typeText = ft.Params[i].String()
		}
		paramInfos = append(paramInfos, protocol.ParameterInformation{
			Label: hoverdoc.ParamSignature(p, typeText),
		})
	}

	return sig, paramInfos, doc
}

// findCallContext scans backward from the cursor to find the enclosing function call
// and which argument position the cursor is at. Returns ("", 0) if not in a call.
// line and character are 0-based, character in UTF-16 code units.
func findCallContext(content string, line, character int) (string, int) {
	lines := strings.Split(content, "\n")
	if line >= len(lines) {
		return "", 0
	}

	// Build flat offset.
	offset := 0
	for i := 0; i < line; i++ {
		offset += len(lines[i]) + 1 // +1 for \n
	}
	offset += textpos.ByteCol(lines[line], character)

	// Walk backward from offset to find the opening '(' that we're inside.
	depth := 0
	i := offset - 1
	for i >= 0 {
		ch := content[i]
		switch ch {
		case ')':
			depth++
		case '(':
			if depth == 0 {
				// Found the opening paren. Extract the function name before it.
				funcName := extractFuncName(content, i)
				// Count commas between '(' and cursor to determine active param.
				activeParam := countCommas(content, i+1, offset)
				return funcName, activeParam
			}
			depth--
		}
		i--
	}

	return "", 0
}

// extractFuncName extracts the function name (possibly qualified) before an opening paren.
func extractFuncName(content string, parenPos int) string {
	end := parenPos
	// Skip whitespace before paren.
	i := end - 1
	for i >= 0 && (content[i] == ' ' || content[i] == '\t') {
		i--
	}
	if i < 0 {
		return ""
	}

	// Collect identifier chars (including '.' for qualified names), and the
	// `?` that ends a name when the lexer gives it one (lexer.NameEnd).
	nameEnd := i + 1
	wordEnd := nameEnd
	if content[i] == '?' {
		wordEnd = i
		i--
	}
	for i >= 0 && (isIdentByte(content[i]) || content[i] == '.') {
		i--
	}
	if wordEnd < nameEnd {
		wordStart := i + 1 + strings.LastIndexByte(content[i+1:wordEnd], '.') + 1
		if lexer.NameEnd(content, wordStart, wordEnd) != nameEnd {
			return ""
		}
	}
	return content[i+1 : nameEnd]
}

func isIdentByte(c byte) bool {
	return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_'
}

// countCommas counts top-level commas between start and end offsets in content.
func countCommas(content string, start, end int) int {
	count := 0
	depth := 0
	for i := start; i < end && i < len(content); i++ {
		switch content[i] {
		case '(', '[', '{':
			depth++
		case ')', ']', '}':
			depth--
		case ',':
			if depth == 0 {
				count++
			}
		}
	}
	return count
}
