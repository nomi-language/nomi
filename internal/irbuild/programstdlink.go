package irbuild

// Listed std modules lowered once per process and linked by name.
//
// A std module in programStdModules is lowered with the program that reaches
// it (programstd.go): its types are the program's, keyed in the program's
// type registry. Its bodies need not be. The set of listed modules a program
// reaches is lowered once for the process, as a program of its own whose
// files are those modules, and kept: its modules, the std instances its
// bodies asked for, and the linkage name of every declaration it defines
// (link.go). A program that reaches the same set still declares those
// modules (types, signatures, impls, so its own files can name them) but
// lowers none of their bodies: each of their gens is `linked`, and every
// table of the program resolves a linkage name the kept lowering defines to
// the kept symbol (ir.Table.SetLinkage). What a program asks of a linked
// module that the kept lowering lacks, a generic function's instance at one
// of the program's types, is lowered by the linked gen as before, and links
// beside the kept modules. A body both define (a std instance the program
// asks for too) is kept once, the kept lowering's (ir's link-once rule).
//
// The key is the set, not each module, because the builder's declaration
// waves are whole-program: one lowering of http and of url gives each the
// other's symbols, and two lowerings would give url two. A program that
// reaches another set lowers that set once in turn. Keeping one lowering of
// every listed module for all programs is what stored objects make cheap
// (Stage 2): decoding it costs less than lowering a set.
//
// Not linked: a program whose entry is a listed module (its `//!` cases), a
// shared module's cases that import listed modules (Program.stdCases), and a
// listed module checked from edited source with its twins, whose sibling
// modules must name the edited declarations rather than the kept ones.

import (
	"slices"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/std"
)

// linkedStd is one set of listed std modules, lowered once for the process.
type linkedStd struct {
	// mods are the set's modules and the std instances their bodies asked
	// for, in the order the lowering produced them.
	mods []*ir.Module
	// units are the set's own modules, the first of mods.
	units []*ir.Module
	// defined is every linkage name the modules name, to its symbol: what
	// a program's tables import.
	defined map[string]*ir.Symbol
	// own is the linkage name of every function and cell the modules
	// define, for the link-once drop. A program reaches a kept symbol only
	// by its linkage name, so one with none is never also the program's.
	own map[string]bool
	// literals are the typed literals the set's bodies lowered, which a
	// program that links it checks at load.
	literals []LiteralSite
	// unsupported and masked are the set's refusals, reported with each
	// program that links it as they were when it lowered the set itself.
	unsupported []Unsupported
	masked      []Suppression
	// synthRefused is each synthesized impl block of the set whose
	// speculative lowering failed (gen.emitSynthImpls), so a program's
	// linked gen refuses it without lowering it again.
	synthRefused map[*ast.ImplBlock]bool
	err          error
}

var linkedStdSets struct {
	sync.Mutex
	byKey map[string]*linkedStdOnce
}

type linkedStdOnce struct {
	once sync.Once
	v    *linkedStd
	// asked is how many lowerings have reached the set.
	asked int
}

// linkedStdFor is the kept lowering of the listed modules names, sorted, or
// nil for the first program of the process that reaches the set, which
// lowers them with itself as before. The second program lowers the set to
// keep, and every later one links it. A process that lowers one program
// (`nomi run`, `nomi build`) so pays no lowering it does not use: keeping
// the set costs one more lowering of it and a program's declaration of its
// modules, about 40 ms for the HTTP chapter's first tour block, which only
// a later program earns back.
func linkedStdFor(names []string) *linkedStd {
	key := strings.Join(names, ",")
	linkedStdSets.Lock()
	if linkedStdSets.byKey == nil {
		linkedStdSets.byKey = map[string]*linkedStdOnce{}
	}
	e := linkedStdSets.byKey[key]
	if e == nil {
		e = &linkedStdOnce{}
		linkedStdSets.byKey[key] = e
	}
	e.asked++
	first := e.asked == 1 && !linkStdFirst
	linkedStdSets.Unlock()
	if first {
		return nil
	}
	e.once.Do(func() { e.v = lowerLinkedStd(names) })
	return e.v
}

// linkStdFirst links a set's kept lowering from its first program on, for a
// test that needs every program linked.
var linkStdFirst bool

// lowerLinkedStd lowers the listed modules names as a program of their own.
func lowerLinkedStd(names []string) *linkedStd {
	// The host's decline hooks belong to the program being loaded, which is
	// not this one (stdlibLowering's reason).
	observed, at := IRDeclineObserved, IRDeclineAt
	IRDeclineObserved, IRDeclineAt = nil, nil
	defer func() { IRDeclineObserved, IRDeclineAt = observed, at }()
	p := &Program{noLinkStd: true}
	for _, name := range names {
		p.Modules = append(p.Modules, programStdModule(name))
	}
	res, refusal, err := GenerateIR(p)
	if err != nil {
		return &linkedStd{err: err}
	}
	out := &linkedStd{defined: map[string]*ir.Symbol{}, own: map[string]bool{}, literals: res.Literals,
		synthRefused: res.synthRefused}
	if u, ok := refusal.(*UnsupportedError); ok && u != nil {
		out.unsupported, out.masked = u.Items, u.Suppressed
	}
	out.mods = append(append(out.mods, res.IR...), res.instMods...)
	out.units = out.mods[:len(res.IR):len(res.IR)]
	for _, m := range out.mods {
		for _, s := range ir.ModuleSymbols(m) {
			if s.Link() != "" {
				out.defined[s.Link()] = s
			}
		}
		for _, f := range m.Funcs() {
			if f.Sym() != nil {
				if l := f.Sym().Link(); l != "" {
					out.own[l] = true
				}
			}
		}
		for _, c := range m.Cells() {
			if l := c.Sym().Link(); l != "" {
				out.own[l] = true
			}
		}
	}
	return out
}

// linkedStdNames is the listed modules p's lowering may link (p's modules
// past index from, added by withProgramStd), or nil when p links none.
func linkedStdNames(p *Program, from int) []string {
	if p.noLinkStd || p.stdCases != nil || from >= len(p.Modules) {
		return nil
	}
	if strings.HasPrefix(p.Modules[0].Name, "std/") {
		return nil
	}
	shared := programStdModuleNodes()
	var names []string
	for i := range p.Modules {
		m := &p.Modules[i]
		if m.twins != nil {
			return nil
		}
		if i < from {
			continue
		}
		name, inStd := strings.CutPrefix(m.Name, "std/")
		if !inStd || !sameNodes(shared[name], m.Nodes) {
			return nil
		}
		names = append(names, name)
	}
	if !slices.IsSorted(names) {
		return nil
	}
	return names
}

// programStdModule is the listed module name as one Module of a program,
// from the shared analysis.
func programStdModule(name string) Module {
	lib := std.Shared()
	return Module{
		Path:  lib.SourcePath(name),
		Name:  "std/" + name,
		Nodes: programStdModuleNodes()[name],
		FA:    lib.Files[name],
	}
}

// dropLinkedDuplicates removes from each module of the program's lowering a
// function or cell the kept lowering defines: the same body, lowered twice
// (ir's link-once rule).
func dropLinkedDuplicates(mods []*ir.Module, ls *linkedStd) {
	for _, m := range mods {
		for _, f := range append([]*ir.Func(nil), m.Funcs()...) {
			if ls.defines(f.Sym()) {
				m.RemoveFunc(f)
			}
		}
		for _, c := range append([]*ir.Cell(nil), m.Cells()...) {
			if ls.defines(c.Sym()) {
				m.RemoveCell(c)
			}
		}
	}
}

// retains reports whether g's lowering, or the kept lowering of a linked
// module, holds fn's body.
func (g *gen) retains(fn *ir.Symbol) bool {
	if g == nil {
		return false
	}
	if g.irMod != nil && g.irMod.FuncFor(fn) != nil {
		return true
	}
	return g.reg != nil && g.reg.linked.defines(fn)
}

// defines reports whether the kept lowering defines sym's function or cell:
// sym is the one symbol it made under its linkage name.
func (ls *linkedStd) defines(sym *ir.Symbol) bool {
	if ls == nil || sym == nil || sym.Link() == "" || !ls.own[sym.Link()] {
		return false
	}
	return ls.defined[sym.Link()] == sym
}

// synthRefused is each synthesized impl block of gens whose speculative
// lowering failed.
func synthRefused(gens []*gen) map[*ast.ImplBlock]bool {
	out := map[*ast.ImplBlock]bool{}
	for _, g := range gens {
		for _, d := range g.implOrder {
			if d.synth && !d.lowerable && d.why == "impl block" && d.decl != nil {
				out[d.decl] = true
			}
		}
	}
	return out
}

// settleLinkedSynthImpls is emitSynthImpls for a linked gen: the verdict of
// each synthesized block is the kept lowering's, which lowered its body.
func (g *gen) settleLinkedSynthImpls() {
	for _, d := range g.implOrder {
		if d.synth && d.lowerable && g.reg.linked.synthRefused[d.decl] {
			d.lowerable = false
			d.why = "impl block"
			d.whyDetail = d.label()
		}
	}
}
