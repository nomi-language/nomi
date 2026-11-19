package lsp

import (
	"fmt"
	"io"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"

	protocol "github.com/tliron/glsp/protocol_3_16"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/vmhost"
)

// WHAT A PROJECT'S PROGRAMS REACH, IN ITS NOMI.TOML.
//
// A name in nomi.toml's capability lists is answered from what the
// programs `nomi check` checks in the project reach, worked out as `nomi
// capabilities` works it out (frontend.CheckedFiles, vmhost.ReachedAll):
// from the Nomi files as they are on disk, with the editor's text of
// nomi.toml. Hover on a std name shows the calls that need it, as `nomi
// capabilities --why` prints them, and references answer those calls.
// The answer is worked out once per project and kept until a nomi.toml or
// a Nomi file changes (projectReaches.changed). A project with a program
// that does not check has no answer, since what it reaches is unknown.

// projectReaches holds what each project's programs reach, by the
// project's root.
type projectReaches struct {
	mu    sync.Mutex
	roots map[string]*rootReach
	// gen counts the changes; a reach worked out before the latest is
	// worked out again.
	gen int
	// computed counts the reaches worked out (tests).
	computed atomic.Int64
}

// rootReach is one project's reach: reach, of the generation gen (-1 for
// none yet), nil when a program does not check. compute is held while it
// is worked out, so two requests work it out once.
type rootReach struct {
	compute sync.Mutex
	gen     int
	reach   *vmhost.Reach
}

// changed drops every project's reach: a nomi.toml or a Nomi file changed.
func (p *projectReaches) changed() {
	p.mu.Lock()
	p.gen++
	p.mu.Unlock()
}

// of is what the programs of the project at root reach, worked out when
// what was kept is older than the latest change; nil when a program does
// not check.
func (p *projectReaches) of(root string) *vmhost.Reach {
	p.mu.Lock()
	if p.roots == nil {
		p.roots = map[string]*rootReach{}
	}
	rr := p.roots[root]
	if rr == nil {
		rr = &rootReach{gen: -1}
		p.roots[root] = rr
	}
	p.mu.Unlock()
	rr.compute.Lock()
	defer rr.compute.Unlock()
	p.mu.Lock()
	gen := p.gen
	if rr.gen == gen {
		r := rr.reach
		p.mu.Unlock()
		return r
	}
	p.mu.Unlock()
	r := projectReach(root)
	p.computed.Add(1)
	p.mu.Lock()
	if p.gen == gen {
		rr.gen, rr.reach = gen, r
	}
	p.mu.Unlock()
	return r
}

// projectReach is what the programs `nomi check root` checks reach, as
// `nomi capabilities root` works it out; nil when one does not check, or
// the compiler panics.
func projectReach(root string) (r *vmhost.Reach) {
	defer func() {
		if recover() != nil {
			r = nil
		}
	}()
	files, _, _, err := frontend.CheckedFiles(root)
	if err != nil {
		return nil
	}
	return vmhost.ReachedAll(files, nil, vmhost.WithWarnings(io.Discard))
}

// manifestHover is the hover at pos in the nomi.toml at uri: on a std name
// in a capability list, the calls that need it there (nameHover); nil
// anywhere else.
func (s *Server) manifestHover(uri string, pos protocol.Position) *protocol.Hover {
	text, _ := s.contentForURI(protocol.DocumentUri(uri))
	at := manifestPlaceAt(text, pos)
	name, start, end, ok := at.quoted()
	if !ok {
		return nil
	}
	root := filepath.Dir(uriToPath(uri))
	var md string
	switch list := at.list(); {
	case isStdList(list) && strings.HasPrefix(name, "std::"):
		md = nameHover(s.reaches.of(root), list, at.key, name)
	default:
		return nil
	}
	return &protocol.Hover{
		Contents: protocol.MarkupContent{Kind: protocol.MarkupKindMarkdown, Value: md},
		Range:    ptrRange(at.quotedRange(start, end)),
	}
}

// manifestReferences are the calls the std name at pos in the nomi.toml at
// uri is needed by in its list (neededBy), each at its callee.
func (s *Server) manifestReferences(uri string, pos protocol.Position) []protocol.Location {
	text, _ := s.contentForURI(protocol.DocumentUri(uri))
	at := manifestPlaceAt(text, pos)
	name, _, _, ok := at.quoted()
	list := at.list()
	if !ok || !isStdList(list) {
		return nil
	}
	r := s.reaches.of(filepath.Dir(uriToPath(uri)))
	if r == nil {
		return nil
	}
	var out []protocol.Location
	for _, c := range neededBy(r, list, at.key, name) {
		target := protocol.DocumentUri(pathToURI(c.Path))
		rng := posRange(c.Line, c.Col, c.EndLine, c.EndCol)
		// The calls are in the files as the programs read them, from disk.
		if text, ok := diskContent(target); ok {
			rng = newLineIndex(text).utf16Range(rng)
		}
		out = append(out, protocol.Location{URI: target, Range: rng})
	}
	return out
}

// isStdList reports whether list, as a change names it, holds std names.
func isStdList(list string) bool {
	switch list {
	case analysis.ListSelfStd, analysis.ListSelfStdInTests, analysis.ListDepsStd, analysis.ListDepsStdInTests, analysis.ListDepsModules:
		return true
	}
	return false
}

// maxHoverCalls is how many calls a hover on a name lists before it counts
// the rest.
const maxHoverCalls = 10

// nameHover is what a hover on the std name in list (module's entry for
// ListDepsModules) says, r being what the project's programs reach: the
// calls that need it there, as `nomi capabilities --why` prints them, at
// most maxHoverCalls; that nothing there reaches it; or, for no r, that
// what reaches it is not known.
func nameHover(r *vmhost.Reach, list, module, name string) string {
	if r == nil {
		return fmt.Sprintf("What reaches `%s` is known once every program of this project checks.", name)
	}
	calls := neededBy(r, list, module, name)
	if len(calls) == 0 {
		msg := nothingReaches(list, module, name)
		return strings.ToUpper(msg[:1]) + msg[1:] + "."
	}
	var b strings.Builder
	r.WriteWhy(&b, name, calls, maxHoverCalls)
	return "```text\n" + b.String() + "```"
}

// neededBy is each call r reaches that reaches name and that list holds
// (Reach.Why): a call in the project's own files for [capabilities.self]'s
// lists, in a dependency's for [capabilities.deps]', and in module's for
// its entry under [capabilities.deps.modules].
func neededBy(r *vmhost.Reach, list, module, name string) []vmhost.WhyCall {
	calls, err := r.Why(name)
	if err != nil {
		return nil
	}
	var out []vmhost.WhyCall
	for _, c := range calls {
		self := c.Module == r.Project
		switch list {
		case analysis.ListSelfStd, analysis.ListSelfStdInTests:
			if !self {
				continue
			}
		case analysis.ListDepsModules:
			if c.Module != module {
				continue
			}
		default:
			if self {
				continue
			}
		}
		out = append(out, c)
	}
	return out
}

// nothingReaches says that no call list holds reaches name (neededBy),
// naming the code list holds.
func nothingReaches(list, module, name string) string {
	switch list {
	case analysis.ListSelfStd, analysis.ListSelfStdInTests:
		return fmt.Sprintf("nothing in this module's own code reaches %s", name)
	case analysis.ListDepsModules:
		return fmt.Sprintf("nothing in %s reaches %s", module, name)
	}
	return fmt.Sprintf("no dependency reaches %s", name)
}
