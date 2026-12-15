package completion

import (
	"fmt"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/hoverdoc"
	"github.com/nomi-language/nomi/internal/textpos"
	"github.com/nomi-language/nomi/std"
)

// candidate is one thing completion may offer, before it is matched against
// the typed prefix and rendered.
type candidate struct {
	label string
	kind  Kind
	// sym is the symbol the candidate names, when there is one: its
	// signature is the item's detail and its hover the item's
	// documentation.
	sym *analysis.Symbol
	// locality ranks where the name comes from: 0 a local, 1 the same
	// file, 2 an import, the prelude or an owner, 3 a name that needs an
	// import.
	locality int
	// order breaks ties before the label does, for a list whose order is
	// meaningful (a test group's keywords).
	order int
	// detail and doc stand in for a symbol's signature and hover when the
	// candidate has no symbol (a field, a keyword, a path).
	detail, doc string
	// typ is the candidate's value type, for ranking against the type the
	// position expects. A symbol's own type is used when typ is nil.
	typ analysis.Type
	// insert replaces the label as the inserted text; filter replaces it
	// as the text the client matches what was typed against.
	insert, filter string
	// noCall keeps a function from being inserted as a call.
	noCall bool
	// callable marks a function candidate with no symbol (one from a
	// closed file's index entry), and callParams are its required
	// parameters' names, as callParams reads them from a symbol's node.
	callable   bool
	callParams []string
	// snippet is the candidate's text for a client with snippet support;
	// insert (or the label) is the plain-text fallback. asIs marks a
	// multi-line text already indented for its place, which the client
	// must not re-indent.
	snippet string
	asIs    bool
	// importFrom is the import accepting the candidate adds, nil when it
	// needs none.
	importFrom *analysis.MissingImport
	// first ranks the candidate above every other: the type a parameter's
	// name names.
	first bool
}

func symbolKindToCompletionKind(kind analysis.SymbolKind) Kind {
	switch kind {
	case analysis.SymbolFunction:
		return KindFunction
	case analysis.SymbolStruct:
		return KindStruct
	case analysis.SymbolEnum:
		return KindEnum
	case analysis.SymbolEnumVariant:
		return KindEnumMember
	case analysis.SymbolType:
		return KindClass
	case analysis.SymbolTypeAlias:
		return KindClass
	case analysis.SymbolInterface:
		return KindInterface
	case analysis.SymbolParam:
		return KindVariable
	case analysis.SymbolBinding:
		return KindVariable
	case analysis.SymbolOnce:
		return KindConstant
	case analysis.SymbolField:
		return KindField
	case analysis.SymbolModule:
		return KindModule
	case analysis.SymbolInterfaceMethod:
		return KindMethod
	default:
		return KindText
	}
}

// Env is what a completion reads besides the document it completes in.
type Env struct {
	// Docs holds the editor's documents and the project's indexed files:
	// the project root, the files a name can be imported from, a file's
	// public names. It is required.
	Docs *analysis.DocumentManager
	// Std is the stdlib whose modules an import path and an import can
	// name, nil for none.
	Std *std.StdLib
	// Snippets reports a client that inserts snippets.
	Snippets bool
	// ModuleText answers the text of the project file a module key names
	// (`shapes`), where a typed literal's examples are read from its
	// type's docs. Nil reads only the document and the stdlib.
	ModuleText func(key string) (string, bool)
}

// Result is a completion's answer.
type Result struct {
	// Items are ranked, best first. They are nil when the position offers
	// nothing it could (a typed literal whose type's docs write no
	// example), and empty when nothing offered matched.
	Items []Item
	// Incomplete marks a list the client asks for again as the word grows.
	Incomplete bool
	r          *completionRequest
}

// TextNodes is the top-level tree of the text the items' offsets are in,
// which an edit adding an item's import is computed against.
func (res *Result) TextNodes() []ast.Node { return res.r.textNodes() }

// Item is one completion item. Its offsets are bytes of the text the
// request completed in.
type Item struct {
	Label string
	Kind  Kind
	// Detail is the one-line signature or description: a symbol's
	// signature as hover renders it. It does not name Import.
	Detail string
	// Filter, when set, is the text the client matches what was typed
	// against in place of Label.
	Filter string
	// Text replaces the bytes Start to End: what was typed of the word
	// before the cursor and the rest of the identifier after it. It is a
	// snippet when Snippet is set.
	Text       string
	Snippet    bool
	Start, End int
	// Indent says how the client indents a multi-line Text.
	Indent Indent
	// Import is the import accepting the item adds, nil when it needs none.
	Import *analysis.MissingImport

	// hasDoc reports documentation, which Doc renders from sym or doc.
	hasDoc bool
	sym    *analysis.Symbol
	fa     *analysis.FileAnalysis
	doc    string
}

// Indent is how a client indents a multi-line inserted text.
type Indent int

const (
	// IndentDefault leaves it to the client.
	IndentDefault Indent = iota
	// IndentAsIs keeps the text as written: it is already indented for its
	// place.
	IndentAsIs
	// IndentAdjust gives every line after the first the indentation of the
	// line the edit starts on; the text is written relative to it.
	IndentAdjust
)

// HasDoc reports whether the item has documentation.
func (it *Item) HasDoc() bool { return it.hasDoc }

// Doc is the item's documentation in Markdown: the symbol's hover below
// its signature, or the candidate's own text, "" for none.
func (it *Item) Doc() string {
	if it.doc == "" && it.sym != nil {
		_, doc := hoverdoc.SignatureAndDoc(it.sym, it.fa)
		return doc
	}
	return it.doc
}

// completionRequest carries one request's inputs through the sources.
type completionRequest struct {
	env   Env
	doc   *analysis.DocSnapshot
	fa    *analysis.FileAnalysis
	pos   analysis.Pos
	scope *analysis.Scope
	ctx   completionContext

	// doc's Content is the latest text, but its Nodes and fa may be of an
	// older text; positions maps the latest text's positions into theirs.
	positions completionPositions
	// starts are the starts of the lines of doc's Content.
	starts []int
	// parsed is doc's Content parsed, once a source needs it and reparsed
	// is set (textNodes).
	parsed   []ast.Node
	reparsed bool
	// expected is the type the position expects, nil when unknown.
	expected analysis.Type
	// incomplete marks the list as one the client should ask for again as
	// the word grows: a source that offers only to a typed prefix ran.
	incomplete bool
}

// Complete answers the completions at pos (1-based, byte column) of snap's
// latest text (Text), whose lines start at starts (textpos.LineStarts),
// for a request a trigger character opened ("" for one the user invoked
// or a typed word opened), or nil when the position offers nothing. Names,
// scopes and types are read from snap's analysis, which may be of an older
// text (Content); positions map between the two. A typed literal's body
// offers its type's examples, read from the latest text.
func Complete(env Env, snap *analysis.DocSnapshot, starts []int, pos analysis.Pos, trigger string) *Result {
	positions := newCompletionPositions(snap.Content, snap.Text)
	view := *snap
	view.Content = snap.Text
	doc := &view
	if doc.Analysis == nil {
		return nil
	}
	off := textpos.Offset(starts, pos.Line, pos.Col)
	if off > len(doc.Content) {
		off = len(doc.Content)
	}
	if !triggerMayOpen(trigger, doc.Content, off) {
		return nil
	}
	if trigger == "}" {
		// An auto-pair plugin typed the `}` of `Point{}` right after the
		// user's `{`, and a client that reports only the last character
		// typed (blink.cmp) sends that instead: answer it as the `{`.
		trigger = "{"
	}
	r := &completionRequest{env: env, doc: doc, fa: doc.Analysis, pos: pos, positions: positions, starts: starts}
	// A literal body is read from the latest text (doc.Content here);
	// literalCompletions reads only names from the analysis.
	if lb, ok := literalBodyAt(doc.Content, off); ok {
		return &Result{Items: r.literalCompletions(lb), r: r}
	}
	if trigger == `"` || trigger == "`" {
		return nil
	}
	r.scope = doc.Analysis.ScopeAt(positions.scopePos(pos))
	if r.scope == nil {
		r.scope = doc.Analysis.ModuleScope
	}
	r.ctx = classifyCompletion(doc.Content, off)
	r.demoteMapSpreadField()

	if (trigger == "{" || trigger == ",") && r.ctx.kind != ctxStructField && r.ctx.kind != ctxPatternField {
		return nil
	}
	if r.ctx.kind == ctxStructField && trigger == "" && r.bareBraceOpensBlock() {
		// `n: Int = {‸}`: no struct is expected, so the `{` is as likely a
		// block's, and an invoked request offers what a block's first
		// statement can name.
		r.ctx = classifyAsBlock(doc.Content, off)
	}
	if trigger == ":" && r.ctx.kind != ctxType {
		return nil
	}
	r.expected = r.expectedType()
	return &Result{Items: r.items(r.candidates()), Incomplete: r.incomplete, r: r}
}

// bareBraceOpensBlock reports whether the struct literal the cursor's field
// label is in is a `{` with no name, no spread and no field written but the
// one being typed, at a position that expects no struct: a brace a block
// opens as well, with no fields to offer.
func (r *completionRequest) bareBraceOpensBlock() bool {
	lit := r.ctx.structLit
	if lit == nil || lit.TypeName != nil || lit.Spread != nil || len(lit.Fields) > 1 {
		return false
	}
	return len(r.structFieldCandidates()) == 0
}

// demoteMapSpreadField makes the slot after `{..base, ` an expression
// when base is a map, and the first slot of a `{` where no struct is
// expected: the next element is an entry's key, `key => value`, not a field
// label.
func (r *completionRequest) demoteMapSpreadField() {
	lit := r.ctx.structLit
	if r.ctx.kind != ctxStructField || lit == nil {
		return
	}
	if lit.Spread == nil {
		// `{co‸}` where no struct is expected is a map's first key as
		// much as a field: with no fields to offer, offer values.
		if lit.TypeName == nil && len(fieldsOf(r.structLitType(r.ctx.hit, 1, lit))) == 0 {
			r.ctx.kind = ctxExpr
		}
		return
	}
	if _, isMap := analysis.ResolveTypeVar(r.exprType(lit.Spread)).(*analysis.MapType); isMap {
		r.ctx.kind = ctxExpr
	}
}

// triggerMayOpen decides, from the text alone, whether a trigger character
// can lead anywhere, so the common `>` of a case arm's `->` or a comparison
// and the `{` of a block cost nothing: `>` only completes the `|>` of a pipe
// or the return type after a signature's `)` (`fn f() ->`), and `{`
// only a struct literal's fields, whose `{` follows its type name or `.`
// (`Point{`, `{`; braceMayOpenLiteral), a quote or backtick only a typed literal's body (`Date"`),
// and `:` only an annotation, whose `:` follows the annotated name.
func triggerMayOpen(trigger, content string, off int) bool {
	switch trigger {
	case ">":
		if off < 2 {
			return false
		}
		if content[off-2:off] == "|>" {
			return true
		}
		i := off - 2
		for i > 0 && content[i-1] == ' ' {
			i--
		}
		return content[off-2:off] == "->" && i > 0 && content[i-1] == ')' && !endsLambdaHeader(content, off-2)
	case "{":
		return off >= 2 && content[off-1] == '{' && braceMayOpenLiteral(content, off-1)
	case ",":
		// Only the next field of a struct literal or pattern; the
		// classification decides, so a comma in a call, a list or a tuple
		// opens nothing.
		return off >= 1 && content[off-1] == ','
	case "}":
		// Only the `}` an auto-pair plugin closes `Point{` or `{` with, the
		// cursor between the braces; a `}` closing a block opens nothing.

		return off >= 2 && off < len(content) && content[off-1] == '{' && content[off] == '}' && braceMayOpenLiteral(content, off-1)
	case `"`, "`":
		// A typed literal's opener follows its type's name (`Date"`).
		return off >= 2 && content[off-1] == trigger[0] && IsWordByte(content[off-2])
	case ":":
		// An annotation's `:` follows the annotated name (`game:`).
		return off >= 2 && content[off-1] == ':' && IsWordByte(content[off-2])
	case "$", "[":
		// A catalog's triggers (catalogs.go).
		return false
	}
	return true
}

// braceMayOpenLiteral reports, from the text alone, whether the `{` at brace
// can open a struct literal: against a type or variant name (`Point{`,
// `geo.Point{`, `.Circle{`), or with no name where a value starts (`= {`,
// `({`, `[{`, `, {`, `: {`, an arm's or a lambda's `-> {`, `return {`, a
// line's first `{`), where a struct with no name stands. A `{` after a
// condition, a signature or any other word opens no literal, and after `#`
// or `%` a map, so it costs nothing.
func braceMayOpenLiteral(content string, brace int) bool {
	i := brace
	for i > 0 && (IsWordByte(content[i-1]) || content[i-1] == '.') {
		i--
	}
	if i < brace {
		name := content[i:brace]
		if i >= 1 && (content[i-1] == '#' || content[i-1] == '%') {
			return false
		}
		last := name[strings.LastIndexByte(name, '.')+1:]
		return last != "" && last[0] >= 'A' && last[0] <= 'Z'
	}
	for i > 0 && (content[i-1] == ' ' || content[i-1] == '\t') {
		i--
	}
	if i == 0 {
		return true
	}
	switch c := content[i-1]; c {
	case '\n', '=', '(', '[', ',', ':', '{':
		return true
	case '>':
		if i < 2 {
			return false
		}
		switch content[i-2] {
		case '=':
			return true // a map entry's value, `k => {`
		case '-':
			// An arm's or a lambda's body; after a signature's `)`, the
			// return type.
			j := i - 2
			for j > 0 && content[j-1] == ' ' {
				j--
			}
			return j == 0 || content[j-1] != ')' || endsLambdaHeader(content, i-2)
		}
		return false
	}
	j := i
	for j > 0 && IsWordByte(content[j-1]) {
		j--
	}
	switch content[j:i] {
	case "return", "break", "dbg":
		return true
	}
	return false
}

// endsLambdaHeader reports whether the `->` at arrow ends a lambda's
// parameters (`fn x -> {`) rather than a case arm's pattern or a
// declaration's return type: walking back along its line, a `fn` word comes
// before any other `->`, and it is not a declaration's `fn`, which a name
// and `(` or `<` follow (`fn f() ->`). A brace after a lambda's arrow opens
// its block body.
func endsLambdaHeader(content string, arrow int) bool {
	for j := arrow - 1; j >= 1 && content[j] != '\n'; j-- {
		if content[j-1] == '-' && content[j] == '>' {
			return false
		}
		if content[j-1] == 'f' && content[j] == 'n' && (j+1 >= len(content) || !IsWordByte(content[j+1])) && (j < 2 || !IsWordByte(content[j-2])) {
			return !declaresFunction(content[j+1 : arrow])
		}
	}
	return false
}

// declaresFunction reports whether rest, the text after a `fn` keyword,
// starts as a declaration does: a lowercase name and then `(` or `<`.
func declaresFunction(rest string) bool {
	rest = strings.TrimLeft(rest, " \t")
	if rest == "" || !(rest[0] >= 'a' && rest[0] <= 'z' || rest[0] == '_') {
		return false
	}
	i := 0
	for i < len(rest) && IsWordByte(rest[i]) {
		i++
	}
	return i < len(rest) && (rest[i] == '(' || rest[i] == '<')
}

// candidates dispatches on the position.
func (r *completionRequest) candidates() []candidate {
	switch r.ctx.kind {
	case ctxTopLevel:
		return r.shapedKeywordCandidates(topLevelKeywords)
	case ctxStatement:
		out := append(r.scopeCandidates(valueSymbol), r.shapedKeywordCandidates(statementKeywords)...)
		out = append(out, r.constructorCandidates()...)
		return append(out, r.autoImportCandidates(true, true)...)
	case ctxExpr:
		out := append(r.scopeCandidates(valueSymbol), r.shapedKeywordCandidates(expressionKeywords)...)
		out = append(out, r.oldCandidates()...)
		out = append(out, r.constructorCandidates()...)
		out = append(out, r.namedArgCandidates()...)
		return append(out, r.autoImportCandidates(true, true)...)
	case ctxPipe:
		return r.pipeCandidates()
	case ctxTestBoot:
		return r.bootCandidates()
	case ctxParamName:
		return r.paramNameCandidates()
	case ctxType:
		if r.ctx.typeQualifier != "" {
			return r.moduleMemberCandidates(r.ctx.typeQualifier, typeSymbol)
		}
		var out []candidate
		if r.ctx.paramSlot == paramSlotType {
			// Ahead of the scope's own entry for the same type, which
			// the dedup in items then drops.
			if c, ok := r.paramTypeCandidate(); ok {
				out = append(out, c)
			}
		}
		out = append(out, r.scopeCandidates(func(sym *analysis.Symbol) bool {
			return typeSymbol(sym) || typeQualifierModule(sym)
		})...)
		return append(out, r.autoImportCandidates(true, false)...)
	case ctxCaseArm:
		return r.caseArmCandidates()
	case ctxStructField:
		return r.structFieldCandidates()
	case ctxPatternField:
		return r.patternFieldCandidates()
	case ctxDeriveIface:
		return r.deriveIfaceCandidates()
	case ctxDeriveType:
		return r.deriveTypeCandidates()
	case ctxPattern:
		return r.scopeCandidates(func(sym *analysis.Symbol) bool {
			return sym.Kind == analysis.SymbolEnumVariant || sym.Kind == analysis.SymbolEnum || sym.Kind == analysis.SymbolStruct
		})
	case ctxDotVariant:
		return r.variantCandidates()
	case ctxMember:
		return r.memberCandidates()
	case ctxTestGroup:
		return testGroupCandidates(r.ctx.groupHas, r.lineIndent())
	case ctxImportPath:
		return r.importPathCandidates()
	case ctxImportName:
		return r.importNameCandidates()
	case ctxImplItem:
		return r.implStubCandidates()
	case ctxPathSegment:
		return r.pathSegmentCandidates()
	}
	return nil
}

// items filters the candidates against the typed prefix, ranks them and
// renders the items.
func (r *completionRequest) items(cands []candidate) []Item {
	type ranked struct {
		c     candidate
		match int
		fits  bool
	}
	var kept []ranked
	seen := map[string]bool{}
	for _, c := range cands {
		key := c.label
		if c.importFrom != nil {
			key += "\x00" + c.importFrom.ImportSpec()
		}
		if seen[key] {
			continue
		}
		q, ok := matchQuality(r.ctx.prefix, c.label)
		if c.filter != "" {
			// A candidate with a filter matches by it, or by its label
			// when what was typed starts the label: `ma` finds `Iter.map`
			// by its name and `pictu` finds `picture.fill` by its module.
			// One the label matched goes out with no filter, so that the
			// client matches what is typed next against the label too.
			ok = ok && q <= 2
			fq, fok := matchQuality(r.ctx.prefix, c.filter)
			if fok && (!ok || fq <= q) {
				q, ok = fq, true
			} else {
				c.filter = ""
			}
		}
		if !ok {
			continue
		}
		seen[key] = true
		fits := r.expected != nil && c.kind != KindKeyword && r.typeFits(r.candidateType(c), r.expected)
		kept = append(kept, ranked{c, q, fits})
	}
	// Ranking: the type a parameter's name names first, then a candidate
	// whose type fits the expected type, then how well it matches what was
	// typed, then locals, the file's own names, imported names, and names
	// that need an import.
	sort.SliceStable(kept, func(i, j int) bool {
		a, b := kept[i], kept[j]
		if a.c.first != b.c.first {
			return a.c.first
		}
		if a.fits != b.fits {
			return a.fits
		}
		if a.match != b.match {
			return a.match < b.match
		}
		if a.c.locality != b.c.locality {
			return a.c.locality < b.c.locality
		}
		if a.c.order != b.c.order {
			return a.c.order < b.c.order
		}
		return a.c.label < b.c.label
	})
	items := make([]Item, 0, len(kept))
	for _, k := range kept {
		items = append(items, r.render(k.c))
	}
	return items
}

// render builds the item for a ranked candidate. The detail is the
// signature as hover renders it, and the documentation is rendered when it
// is asked for (Item.Doc). The item replaces the word at the cursor: what
// was typed before it and the rest of the identifier after it, a
// predicate's `?` included.
func (r *completionRequest) render(c candidate) Item {
	item := Item{Label: c.label, Kind: c.kind, Filter: c.filter, Start: r.ctx.start, End: r.ctx.end, Import: c.importFrom}
	item.Detail, item.hasDoc = c.detail, c.doc != ""
	if c.sym != nil {
		sig, doc := hoverdoc.SignatureAndDoc(c.sym, r.fa)
		if item.Detail == "" {
			item.Detail = sig
		}
		item.hasDoc = item.hasDoc || doc != ""
	}
	if item.hasDoc {
		item.sym, item.fa, item.doc = c.sym, r.fa, c.doc
	}
	text, snippet := r.insertText(c)
	if (r.ctx.kind == ctxStructField || r.ctx.kind == ctxPatternField) && r.ctx.start > 0 && r.doc.Content[r.ctx.start-1] == ',' {
		// Accepted straight after the `,` that opened the list: the space
		// the formatter puts after it comes with the field.
		text = " " + text
	}
	if c.asIs {
		item.Indent = IndentAsIs
		if snippet && strings.Contains(text, "\n") {
			// A snippet's later lines get the edit line's indentation from
			// the client: Neovim's vim.snippet.expand prepends it whatever
			// the insert mode says, and adjustIndentation asks every client
			// for the same. So they are sent relative to that line.
			text = relativeToLineIndent(text, r.lineIndent())
			item.Indent = IndentAdjust
		}
	}
	item.Text, item.Snippet = text, snippet
	return item
}

// relativeToLineIndent removes indent from the start of each line of text
// after the first, so a client that indents those lines by the edit line's
// indentation puts them back where they were written.
func relativeToLineIndent(text, indent string) string {
	if indent == "" {
		return text
	}
	lines := strings.Split(text, "\n")
	for i := 1; i < len(lines); i++ {
		lines[i] = strings.TrimPrefix(lines[i], indent)
	}
	return strings.Join(lines, "\n")
}

// insertText is the text an accepted candidate inserts, and whether it is a
// snippet. A function in a position that calls it gets its parentheses, with
// one placeholder per parameter the call must pass: a parameter with a
// default is left out, and so is the first parameter of a pipe stage, which
// the piped value fills. Without snippet support a call with no required
// argument gets `()` and any other call gets its bare name; signature help
// takes over at the `(`.
func (r *completionRequest) insertText(c candidate) (string, bool) {
	base := c.insert
	if base == "" {
		base = c.label
	}
	if c.snippet != "" {
		if r.env.Snippets {
			return c.snippet, true
		}
		return base, false
	}
	params, ok := r.callParams(c)
	if !ok {
		return base, false
	}
	if !r.env.Snippets {
		if len(params) == 0 {
			return base + "()", false
		}
		return base, false
	}
	var b strings.Builder
	b.WriteString(snippetEscape(base))
	b.WriteString("(")
	for i, p := range params {
		if i > 0 {
			b.WriteString(", ")
		}
		fmt.Fprintf(&b, "${%d:%s}", i+1, snippetEscape(p))
	}
	b.WriteString(")$0")
	return b.String(), true
}

// callParams returns the names of the parameters a call to c must pass at
// this position, and whether c is called here at all. It is not called in a
// position that is not an expression, when the `(` is already written, or
// when the position expects a function value (`Iter.map(xs, to_|)`).
func (r *completionRequest) callParams(c candidate) ([]string, bool) {
	switch r.ctx.kind {
	case ctxExpr, ctxStatement, ctxMember, ctxPipe, ctxTestBoot:
	default:
		return nil, false
	}
	if c.noCall || (c.sym == nil && !c.callable) || r.ctx.nextIsParen || r.expectsFunction() {
		return nil, false
	}
	var names []string
	if c.sym == nil {
		names = c.callParams
	} else {
		real := realSymbol(c.sym)
		switch real.Kind {
		case analysis.SymbolFunction, analysis.SymbolInterfaceMethod:
		default:
			return nil, false
		}
		switch n := real.Node.(type) {
		case *ast.FuncDef:
			names = requiredParamNames(n.Params)
		case *ast.ExternFunc:
			names = requiredParamNames(n.Params)
		case *ast.InterfaceMethod:
			names = requiredParamNames(n.Params)
		default:
			return nil, false
		}
	}
	if r.pipeStage() && len(names) > 0 {
		names = names[1:]
	}
	return names, true
}

// pipeStage reports whether the call being completed is a pipe stage, whose
// first argument the piped value supplies.
func (r *completionRequest) pipeStage() bool {
	return r.ctx.kind == ctxPipe || (r.ctx.kind == ctxMember && r.ctx.pipeLHS != nil)
}

// expectsFunction reports whether the position expects a function value.
func (r *completionRequest) expectsFunction() bool {
	_, ok := analysis.ResolveTypeVar(r.expected).(*analysis.FuncType)
	return ok
}

// requiredParamNames lists the parameters without a default value, each as
// its signature spells it: a destructuring parameter by its pattern
// (`Days(n)`), never by the binding slot the parser names it.
func requiredParamNames(params []ast.Param) []string {
	var out []string
	for i, p := range params {
		if p.Default != nil {
			continue
		}
		name := hoverdoc.ParamDisplayName(p)
		if name == "" {
			name = fmt.Sprintf("arg%d", i+1)
		}
		out = append(out, name)
	}
	return out
}

// snippetEscape escapes the characters a snippet gives meaning to.
func snippetEscape(s string) string {
	return strings.NewReplacer(`\`, `\\`, `$`, `\$`, `}`, `\}`).Replace(s)
}

// matchQuality reports whether name matches what was typed and how well:
// 0 exactly, 1 as a prefix, 2 as a prefix ignoring case, 3 at word
// boundaries (`ts` for `to_string`, `oA` for `orApply`), 4 as a
// case-insensitive subsequence. An empty prefix matches everything at 1.
func matchQuality(prefix, name string) (int, bool) {
	switch {
	case prefix == "":
		return 1, true
	case name == prefix:
		return 0, true
	case strings.HasPrefix(name, prefix):
		return 1, true
	case strings.HasPrefix(strings.ToLower(name), strings.ToLower(prefix)):
		return 2, true
	case boundaryMatch(prefix, name):
		return 3, true
	case subsequenceMatch(strings.ToLower(prefix), strings.ToLower(name)):
		return 4, true
	}
	return 0, false
}

// boundaryMatch reports whether prefix spells name's words in order, each
// matched by a prefix of the word: `ts`, `to_s` and `tstr` all match
// `to_string`. Words split at `_` and at a lower-to-upper case change.
func boundaryMatch(prefix, name string) bool {
	words := splitWords(name)
	p := strings.ToLower(prefix)
	var match func(p string, w int) bool
	match = func(p string, w int) bool {
		if p == "" {
			return true
		}
		for ; w < len(words); w++ {
			word := strings.ToLower(words[w])
			for n := min(len(word), len(p)); n >= 1; n-- {
				if word[:n] == p[:n] && match(p[n:], w+1) {
					return true
				}
			}
			if w == 0 {
				// The first word must start the match.
				return false
			}
		}
		return false
	}
	return match(p, 0)
}

func splitWords(name string) []string {
	var words []string
	start := 0
	for i := 1; i < len(name); i++ {
		c, prev := name[i], name[i-1]
		switch {
		case c == '_':
			if i > start {
				words = append(words, name[start:i])
			}
			start = i + 1
		case c >= 'A' && c <= 'Z' && prev >= 'a' && prev <= 'z':
			words = append(words, name[start:i])
			start = i
		}
	}
	if start < len(name) {
		words = append(words, strings.TrimRight(name[start:], "?"))
	}
	return words
}

func subsequenceMatch(p, s string) bool {
	i := 0
	for j := 0; j < len(s) && i < len(p); j++ {
		if s[j] == p[i] {
			i++
		}
	}
	return i == len(p)
}
