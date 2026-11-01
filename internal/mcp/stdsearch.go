package mcp

import (
	"sort"
	"strings"
	"sync"
	"unicode"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/hoverdoc"
	"github.com/nomi-language/nomi/std"
)

// stdEntry is one public function of the stdlib, as a program calls it.
type stdEntry struct {
	Name      string `json:"name"` // as called: `Iter.map`, `io.print`
	Module    string `json:"module"`
	Signature string `json:"signature"`
	Doc       string `json:"doc,omitempty"` // the first paragraph
	params    []*typeNode
	ret       *typeNode
}

// stdIndex lists the stdlib's public functions once per process, from the
// analyzed declarations the compiler uses, never a second parse.
var stdIndex = sync.OnceValue(func() []stdEntry {
	lib := std.Shared()
	modules := make([]string, 0, len(lib.Nodes))
	for name := range lib.Nodes {
		if _, internal := analysis.InternalStdModule(name); internal || strings.HasPrefix(name, "_") {
			continue
		}
		modules = append(modules, name)
	}
	sort.Strings(modules)
	var out []stdEntry
	for _, module := range modules {
		for _, n := range lib.Nodes[module] {
			out = append(out, entriesOf(module, n)...)
		}
	}
	return out
})

func entriesOf(module string, n ast.Node) []stdEntry {
	switch d := n.(type) {
	case *ast.FuncDef:
		if d.Public && !d.ImplFunction {
			return []stdEntry{entry(module, module+"."+d.Name, d.Name, d.TypeParams, d.Params, d.ReturnTypeExpr, d.Doc, "")}
		}
	case *ast.ExternFunc:
		if d.Public && !d.ImplFunction {
			return []stdEntry{entry(module, module+"."+d.Name, d.Name, d.TypeParams, d.Params, d.ReturnTypeExpr, d.Doc, "")}
		}
	case *ast.ImplBlock:
		if d.Interface != nil || d.Receiver == nil {
			return nil
		}
		receiver := d.Receiver.TypeString()
		owner := receiver
		if i := strings.IndexByte(owner, '<'); i >= 0 {
			owner = owner[:i]
		}
		var out []stdEntry
		for _, item := range d.Items {
			switch f := item.(type) {
			case *ast.FuncDef:
				if f.Public {
					out = append(out, entry(module, owner+"."+f.Name, f.Name, f.TypeParams, f.Params, f.ReturnTypeExpr, f.Doc, receiver))
				}
			case *ast.ExternFunc:
				if f.Public {
					out = append(out, entry(module, owner+"."+f.Name, f.Name, f.TypeParams, f.Params, f.ReturnTypeExpr, f.Doc, receiver))
				}
			}
		}
		return out
	case *ast.InterfaceDef:
		if !d.Public {
			return nil
		}
		var out []stdEntry
		for i := range d.Methods {
			m := &d.Methods[i]
			e := entry(module, d.Name+"."+m.Name, m.Name, m.TypeParams, m.Params, m.ReturnTypeExpr, m.Doc, d.Name)
			e.Signature = hoverdoc.RenderInterfaceMethodSig(m)
			out = append(out, e)
		}
		return out
	}
	return nil
}

func entry(module, qualified, name string, tps []ast.TypeParam, params []ast.Param, ret ast.TypeExpr, doc, self string) stdEntry {
	e := stdEntry{
		Name:      qualified,
		Module:    module,
		Signature: hoverdoc.RenderFuncSig(name, tps, params, ret),
		Doc:       firstParagraph(doc),
	}
	for _, p := range params {
		if p.TypeAnnotation == nil {
			e.params = append(e.params, &typeNode{name: "?"})
			continue
		}
		e.params = append(e.params, parseType(substituteSelf(p.TypeAnnotation.TypeString(), self)))
	}
	if ret != nil {
		e.ret = parseType(substituteSelf(ret.TypeString(), self))
	} else {
		e.ret = &typeNode{name: "Unit"}
	}
	return e
}

func substituteSelf(t, self string) string {
	if self == "" || t != "self" {
		return t
	}
	return self
}

func firstParagraph(doc string) string {
	doc = strings.TrimSpace(doc)
	if i := strings.Index(doc, "\n\n"); i >= 0 {
		doc = doc[:i]
	}
	return strings.Join(strings.Fields(doc), " ")
}

// searchStd answers the entries whose name holds query, or, when query has
// `->`, whose signature matches it: the same parameter types in any order
// and the same result, a single capital letter in either standing for any
// type, consistently. Exact matches come before ones that instantiate a
// generic.
func searchStd(query string, limit int) []stdEntry {
	query = strings.TrimSpace(query)
	if limit <= 0 {
		limit = 20
	}
	type hit struct {
		e     stdEntry
		score int
	}
	var hits []hit
	if arrow := strings.LastIndex(query, "->"); arrow >= 0 && depthAt(query, arrow) == 0 {
		qParams := splitTop(strings.TrimSpace(trimParens(strings.TrimSpace(query[:arrow]))))
		qp := make([]*typeNode, 0, len(qParams))
		for _, s := range qParams {
			qp = append(qp, parseType(s))
		}
		qr := parseType(strings.TrimSpace(query[arrow+2:]))
		for _, e := range stdIndex() {
			if score, ok := matchSignature(qp, qr, e); ok {
				hits = append(hits, hit{e, score})
			}
		}
	} else {
		q := strings.ToLower(query)
		for _, e := range stdIndex() {
			name := strings.ToLower(e.Name)
			switch {
			case name == q || strings.HasSuffix(name, "."+q):
				hits = append(hits, hit{e, 0})
			case strings.Contains(name, q):
				hits = append(hits, hit{e, 1})
			case q != "" && strings.Contains(strings.ToLower(e.Doc), q):
				hits = append(hits, hit{e, 2})
			}
		}
	}
	sort.SliceStable(hits, func(i, j int) bool { return hits[i].score < hits[j].score })
	out := []stdEntry{}
	for i := 0; i < len(hits) && i < limit; i++ {
		out = append(out, hits[i].e)
	}
	return out
}

// typeNode is a type as written: a name with arguments (`Map<K, V>`), a
// tuple (`#`, args), or a function (`->`, params then the result).
type typeNode struct {
	name string
	args []*typeNode
}

func (t *typeNode) isVar() bool {
	return len(t.args) == 0 && len(t.name) == 1 && unicode.IsUpper(rune(t.name[0]))
}

func parseType(s string) *typeNode {
	s = strings.TrimSpace(s)
	switch {
	case strings.HasPrefix(s, "#("):
		return &typeNode{name: "#", args: parseList(s[2 : len(s)-1])}
	case strings.HasPrefix(s, "("):
		if arrow := topArrow(s); arrow >= 0 {
			params := parseList(trimParens(strings.TrimSpace(s[:arrow])))
			return &typeNode{name: "->", args: append(params, parseType(s[arrow+2:]))}
		}
		return parseType(trimParens(s))
	}
	if i := strings.IndexByte(s, '<'); i > 0 && strings.HasSuffix(s, ">") {
		return &typeNode{name: s[:i], args: parseList(s[i+1 : len(s)-1])}
	}
	return &typeNode{name: s}
}

func parseList(s string) []*typeNode {
	var out []*typeNode
	for _, part := range splitTop(s) {
		out = append(out, parseType(part))
	}
	return out
}

// splitTop splits s at the commas outside brackets.
func splitTop(s string) []string {
	var out []string
	depth, start := 0, 0
	for i, r := range s {
		switch r {
		case '<', '(', '[', '{':
			depth++
		case '>', ')', ']', '}':
			if r == '>' && i > 0 && s[i-1] == '-' {
				continue
			}
			depth--
		case ',':
			if depth == 0 {
				out = append(out, strings.TrimSpace(s[start:i]))
				start = i + 1
			}
		}
	}
	if rest := strings.TrimSpace(s[start:]); rest != "" {
		out = append(out, rest)
	}
	return out
}

func depthAt(s string, at int) int {
	depth := 0
	for i, r := range s[:at] {
		switch r {
		case '<', '(', '[', '{':
			depth++
		case '>', ')', ']', '}':
			if r == '>' && i > 0 && s[i-1] == '-' {
				continue
			}
			depth--
		}
	}
	return depth
}

func topArrow(s string) int {
	for i := 0; i+1 < len(s); i++ {
		if s[i] == '-' && s[i+1] == '>' && depthAt(s, i) == 0 {
			return i
		}
	}
	return -1
}

func trimParens(s string) string {
	if strings.HasPrefix(s, "(") && strings.HasSuffix(s, ")") && depthAt(s, len(s)-1) == 1 {
		return s[1 : len(s)-1]
	}
	return s
}

// matchSignature matches the query's parameters, in any order, and result
// against e's. It answers 0 for a match up to renaming and 1 for one that
// instantiates one of e's type variables.
func matchSignature(qp []*typeNode, qr *typeNode, e stdEntry) (int, bool) {
	if len(qp) != len(e.params) || len(qp) > 5 {
		return 0, false
	}
	best, found := 0, false
	permute(len(qp), func(order []int) bool {
		u := unifier{q: map[string]string{}, c: map[string]*typeNode{}}
		ok := true
		for i, j := range order {
			if !u.unify(qp[i], e.params[j]) {
				ok = false
				break
			}
		}
		if ok && u.unify(qr, e.ret) {
			score := 0
			if u.instantiated {
				score = 1
			}
			if !found || score < best {
				best, found = score, true
			}
			return score == 0
		}
		return false
	})
	return best, found
}

// unifier binds the candidate's type variables to query types, and each
// query variable to one candidate variable.
type unifier struct {
	q            map[string]string    // query variable -> candidate variable
	c            map[string]*typeNode // candidate variable -> query type
	instantiated bool
}

func (u *unifier) unify(q, c *typeNode) bool {
	if c.isVar() {
		if bound, ok := u.c[c.name]; ok {
			return equalType(bound, q)
		}
		if q.isVar() {
			if v, ok := u.q[q.name]; ok && v != c.name {
				return false
			}
			u.q[q.name] = c.name
		} else {
			u.instantiated = true
		}
		u.c[c.name] = q
		return true
	}
	if q.isVar() || q.name != c.name || len(q.args) != len(c.args) {
		return false
	}
	for i := range q.args {
		if !u.unify(q.args[i], c.args[i]) {
			return false
		}
	}
	return true
}

func equalType(a, b *typeNode) bool {
	if a.name != b.name || len(a.args) != len(b.args) {
		return false
	}
	for i := range a.args {
		if !equalType(a.args[i], b.args[i]) {
			return false
		}
	}
	return true
}

// permute calls f with each ordering of 0..n-1 until f answers true.
func permute(n int, f func([]int) bool) {
	order := make([]int, n)
	for i := range order {
		order[i] = i
	}
	var rec func(k int) bool
	rec = func(k int) bool {
		if k == n {
			return f(order)
		}
		for i := k; i < n; i++ {
			order[k], order[i] = order[i], order[k]
			if rec(k + 1) {
				return true
			}
			order[k], order[i] = order[i], order[k]
		}
		return false
	}
	rec(0)
}
