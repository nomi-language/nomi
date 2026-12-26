package irbuild

// The listed std modules' section of a std bundle (stdbundle.go).
//
// keptListedStd is the process's one lowering of every listed module
// (programstdlink.go), and a bundle's listed section holds it so that a
// process decodes only what its programs link. It has two parts.
//
// The first is the lowering's modules, units first and then the std
// instances their bodies asked for, as a table of contents and a body each,
// which the shared section's writer and reader handle (encodeObjectTable,
// readObjectTable): an entry names the modules of the section, and the
// shared modules, to decode with it. Its objects link over the shared
// modules' (stdObjects.base). Beside the table is each module's needs: the
// listed modules a program must reach to link it.
//
// The second is what the lowering says beside its modules, a part for each
// listed module (listedPart): the literal sites, refusals and suppressions
// in its file, its refused synthesized impl blocks, and the asks its bodies
// made for dispatch instances (keptDispatchAsk), which an object does not
// say: a dispatch symbol a module's object names is defined by no module,
// but each program's blocks record their instances under it. A part is read
// once its module is linked, when the stdlib has built the module and what
// it imports: a literal's check, a refused block and the types of an ask
// are std declarations, all of ones the module's file can name.
//
// The layout: bytes the table of contents and bodies; uvarint the unit
// count; per module of the table, uvarint its needs' count and each name;
// uvarint the count of parts, and per part its module's name, uvarint the
// count of the modules its literal sites point into and each one's place in
// the table, and bytes the part. A part is its literal sites, refusals,
// suppressions, refused blocks and asks, each a uvarint count and the items.
// An item but a refused block starts with its place in the whole lowering's
// list, since a list may interleave the modules (inOrder). A literal site's
// cell, which only its module names, is written as its module's place and
// the cell's index in it, its renderer as its module's place plus one (0
// for none) and its index in that module's functions, and its check
// declaration by its declaration name. A refused block is its index among
// its module's nodes. An ask is its interface's spelling
// (analysis.AppendTypeSpelling), uvarint its function's place among the
// interface's functions, and uvarint the count of its type arguments and
// each one's spelling.

import (
	"cmp"
	"errors"
	"fmt"
	"slices"
	"sort"
	"strings"
	"sync"
	"sync/atomic"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/std"
)

// keptListed is the process's one lowering of every listed module.
var keptListed struct {
	once sync.Once
	v    *listedStd
	made atomic.Bool
}

// keptListedStdMade reports whether keptListedStd has answered.
func keptListedStdMade() bool { return keptListed.made.Load() }

// keptListedStd is the process's one lowering of every listed module: the
// bundle's listed section, else one lowered here and written into the
// cached bundle for the next process. This process then runs on the section
// too, as every later one does: linking its objects gives two instance
// modules that define one instance one body (ir.Linker.Define), which the
// lowering keeps apart. A lowering that fails or does not encode is kept as
// its error, and each program lowers the modules it reaches itself.
func keptListedStd() *listedStd {
	keptListed.once.Do(func() {
		stdlibLowering()
		st := &stdBundleState
		if st.listed != nil {
			k, err := readListedSection(st.listed, st.objects)
			if err == nil {
				keptListed.v = k
				return
			}
			stdBundleDebug("listed section not used: %v", err)
		}
		ls, needs := lowerListedStd()
		if ls.err != nil {
			keptListed.v = &listedStd{err: ls.err}
			return
		}
		data, err := encodeListedSection(ls, needs)
		if err == nil {
			if st.shared != nil {
				writeStdBundle(st.shared, data)
			}
			keptListed.v, err = readListedSection(frameSection(data), st.objects)
		}
		if err != nil {
			if testing.Testing() {
				panic("irbuild: the listed std lowering does not make a bundle section: " + err.Error())
			}
			stdBundleDebug("no listed section: %v", err)
			keptListed.v = &listedStd{err: err}
		}
	})
	keptListed.made.Store(true)
	return keptListed.v
}

// listedStdNames is every listed module, sorted.
func listedStdNames() []string {
	names := make([]string, 0, len(programStdModules))
	for name := range programStdModules {
		names = append(names, name)
	}
	slices.Sort(names)
	return names
}

// lowerListedStd lowers every listed module as a program of their own, which
// has the stdlib build them all, and answers the needs of each of its
// instance modules, those of its mods past its units. Its err is set when
// the lowering failed.
func lowerListedStd() (*linkedStd, [][]string) {
	std.Shared().Ensure(listedStdNames()...)
	// p has no decline hooks: the host's belong to the program being
	// loaded, which is not this one (stdlibLowering's reason).
	p := &Program{noLinkStd: true}
	for _, name := range listedStdNames() {
		p.Modules = append(p.Modules, programStdModule(name))
	}
	res, refusal, err := GenerateIR(p)
	if err != nil {
		return &linkedStd{err: err}, nil
	}
	ls := &linkedStd{literals: res.Literals, synthRefused: res.synthRefused, asks: res.dispatchAsks}
	if u, ok := refusal.(*UnsupportedError); ok && u != nil {
		ls.unsupported, ls.masked = u.Items, u.Suppressed
	}
	ls.mods = append(append(ls.mods, res.IR...), res.instMods...)
	ls.units = ls.mods[:len(res.IR):len(res.IR)]
	return ls, res.instNeeds
}

// listedPart is what the kept lowering says of one listed module beside
// its IR: the literal sites, refusals and suppressions in the module's
// file, the impl blocks it refused and the asks its bodies made. A program
// that reaches the module takes them with it.
type listedPart struct {
	// refs are the places in the section's table of the modules whose cells
	// and functions literals point at, and data the rest as the section
	// holds it, until the part is read.
	refs []int
	data []byte

	literals    []placed[LiteralSite]
	unsupported []placed[Unsupported]
	masked      []placed[Suppression]
	refused     []*ast.ImplBlock
	asks        []placed[keptDispatchAsk]
}

// placed is one item of a list of the kept lowering's, with its place in
// the whole list.
type placed[T any] struct {
	at int
	v  T
}

// inOrder is the items of of's list in parts, in the kept lowering's order.
func inOrder[T any](parts []*listedPart, of func(*listedPart) []placed[T]) []T {
	var items []placed[T]
	for _, p := range parts {
		items = append(items, of(p)...)
	}
	slices.SortFunc(items, func(a, b placed[T]) int { return cmp.Compare(a.at, b.at) })
	var out []T
	for _, it := range items {
		out = append(out, it.v)
	}
	return out
}

// listedParts divides what ls says beside its modules among the listed
// modules, by the file each item is in or the module that asked.
func listedParts(ls *linkedStd) (map[string]*listedPart, error) {
	lib := std.Shared()
	parts := map[string]*listedPart{}
	byFile := map[string]*listedPart{}
	refused := 0
	for _, name := range listedStdNames() {
		p := &listedPart{}
		parts[name], byFile[lib.SourcePath(name)] = p, p
		for _, n := range programStdModuleNodes()[name] {
			if b, ok := n.(*ast.ImplBlock); ok && ls.synthRefused[b] {
				p.refused = append(p.refused, b)
				refused++
			}
		}
	}
	if refused != len(ls.synthRefused) {
		return nil, errors.New("the listed std lowering refused an impl block of no listed module")
	}
	outside := func(what, where string) error {
		return fmt.Errorf("the listed std lowering has %s in %s, which is no listed module's", what, where)
	}
	for i, s := range ls.literals {
		p := byFile[s.Path]
		if p == nil {
			return nil, outside("a literal", s.Path)
		}
		p.literals = append(p.literals, placed[LiteralSite]{i, s})
	}
	for i, u := range ls.unsupported {
		p := byFile[u.File]
		if p == nil {
			return nil, outside("a refusal", u.File)
		}
		p.unsupported = append(p.unsupported, placed[Unsupported]{i, u})
	}
	for i, m := range ls.masked {
		p := byFile[m.File]
		if p == nil {
			return nil, outside("a suppression", m.File)
		}
		p.masked = append(p.masked, placed[Suppression]{i, m})
	}
	for i, a := range ls.asks {
		p := parts[a.module]
		if p == nil {
			return nil, outside("an ask", a.module)
		}
		p.asks = append(p.asks, placed[keptDispatchAsk]{i, a})
	}
	return parts, nil
}

// encodeListedSection writes ls, the lowering of every listed module, as a
// bundle's listed section. instNeeds is each instance module's needs.
func encodeListedSection(ls *linkedStd, instNeeds [][]string) ([]byte, error) {
	if stdBundleState.objects == nil {
		return nil, errSharedNotDecoded
	}
	if len(instNeeds) != len(ls.mods)-len(ls.units) {
		return nil, fmt.Errorf("%d instance modules and %d needs", len(ls.mods)-len(ls.units), len(instNeeds))
	}
	byFile := map[string]string{}
	for _, name := range listedStdNames() {
		byFile[std.Shared().SourcePath(name)] = name
	}
	recs := make([]*stdModuleRecord, len(ls.mods))
	needs := make([][]string, len(ls.mods))
	for i, m := range ls.mods {
		recs[i] = &stdModuleRecord{mod: m}
		if i >= len(ls.units) {
			recs[i].name, needs[i] = fmt.Sprintf("instance %d", i-len(ls.units)), instNeeds[i-len(ls.units)]
			continue
		}
		name, ok := byFile[m.Name()]
		if !ok {
			return nil, fmt.Errorf("the listed std lowering has a module of %s, which is no listed module's", m.Name())
		}
		recs[i].name, needs[i] = name, []string{name}
	}
	table, err := encodeObjectTable(recs, stdBundleState.objects)
	if err != nil {
		return nil, err
	}
	w := &bundleWriter{}
	w.str(string(table))
	w.uv(uint64(len(ls.units)))
	for _, n := range needs {
		w.strs(n)
	}
	parts, err := listedParts(ls)
	if err != nil {
		return nil, err
	}
	enc := newListedPartEncoder(ls.mods)
	w.uv(uint64(len(parts)))
	for _, name := range listedStdNames() {
		data, refs, err := enc.encode(name, parts[name])
		if err != nil {
			return nil, fmt.Errorf("std/%s: %w", name, err)
		}
		w.str(name)
		w.uv(uint64(len(refs)))
		for _, at := range refs {
			w.uv(uint64(at))
		}
		w.str(string(data))
	}
	return w.b, nil
}

// errSharedNotDecoded is why a process whose shared lowering did not encode
// has no listed section.
var errSharedNotDecoded = errors.New("the shared stdlib is not decoded from its objects")

// listedPartEncoder writes parts, naming a cell or function by its place.
type listedPartEncoder struct {
	funcAt map[*ir.Func]modulePlace
	cellAt map[*ir.Cell]modulePlace
}

// modulePlace is a function's or cell's module, by its place in the
// section's table, and its index in it.
type modulePlace struct{ mod, i int }

func newListedPartEncoder(mods []*ir.Module) *listedPartEncoder {
	e := &listedPartEncoder{funcAt: map[*ir.Func]modulePlace{}, cellAt: map[*ir.Cell]modulePlace{}}
	for mi, m := range mods {
		for i, f := range m.Funcs() {
			e.funcAt[f] = modulePlace{mi, i}
		}
		for i, c := range m.Cells() {
			e.cellAt[c] = modulePlace{mi, i}
		}
	}
	return e
}

// encode is p, the part of the listed module name, as the section holds it,
// with the places of the modules it points into, sorted.
func (e *listedPartEncoder) encode(name string, p *listedPart) (data []byte, refs []int, err error) {
	var bad, missing []string
	file := stdImageName(&bad)
	names := stdLinkNames()
	w := &bundleWriter{}
	w.uv(uint64(len(p.literals)))
	for _, item := range p.literals {
		s := item.v
		w.uv(uint64(item.at))
		w.str(file(s.Path))
		for _, v := range []int{s.Line, s.Col, s.EndLine, s.EndCol} {
			w.uv(uint64(v))
		}
		w.str(s.Text)
		if at, ok := e.cellAt[s.Cell]; ok {
			w.uv(uint64(at.mod))
			w.uv(uint64(at.i))
			refs = append(refs, at.mod)
		} else {
			missing = append(missing, "the cell of "+s.Text)
		}
		if s.Render == nil {
			w.uv(0)
		} else if at, ok := e.funcAt[s.Render]; ok {
			w.uv(uint64(at.mod + 1))
			w.uv(uint64(at.i))
			refs = append(refs, at.mod)
		} else {
			missing = append(missing, "the renderer of "+s.Text)
		}
		w.bool1(s.Locale)
		w.bool1(s.Currency)
		w.bool1(s.Checked)
		w.bool1(s.Plain)
		w.str(s.Tag)
		w.strs(s.Statics)
		w.uv(uint64(len(s.Slots)))
		for _, sl := range s.Slots {
			w.uv(uint64(sl.Line))
			w.uv(uint64(sl.Col))
		}
		switch check := s.Check.(type) {
		case nil:
			w.str("")
		case *ast.FuncDef:
			d, ok := names[check]
			if !ok {
				missing = append(missing, "the check of "+s.Text)
			}
			w.str(d.String())
		default:
			missing = append(missing, fmt.Sprintf("the check of %s, a %T", s.Text, check))
		}
		w.str(s.CheckName)
		w.uv(uint64(s.CheckLine))
		w.uv(uint64(s.CheckCol))
	}
	w.uv(uint64(len(p.unsupported)))
	for _, item := range p.unsupported {
		u := item.v
		w.uv(uint64(item.at))
		w.str(u.Construct)
		w.str(file(u.File))
		w.uv(uint64(u.Line))
		w.uv(uint64(u.Col))
		w.str(u.Detail)
	}
	w.uv(uint64(len(p.masked)))
	for _, item := range p.masked {
		w.uv(uint64(item.at))
		w.str(file(item.v.File))
		w.uv(uint64(item.v.Line))
	}
	w.uv(uint64(len(p.refused)))
	for i, n := range programStdModuleNodes()[name] {
		if b, ok := n.(*ast.ImplBlock); ok && slices.Contains(p.refused, b) {
			w.uv(uint64(i))
		}
	}
	w.uv(uint64(len(p.asks)))
	for _, item := range p.asks {
		a := item.v
		w.uv(uint64(item.at))
		if err := w.typeSpelling(a.iface); err != nil {
			return nil, nil, err
		}
		w.uv(uint64(a.method))
		w.uv(uint64(len(a.args)))
		for _, t := range a.args {
			if err := w.typeSpelling(t); err != nil {
				return nil, nil, err
			}
		}
	}
	if len(bad) > 0 {
		return nil, nil, fmt.Errorf("the listed std lowering names files outside std: %s", strings.Join(bad, ", "))
	}
	if len(missing) > 0 {
		return nil, nil, fmt.Errorf("the listed std lowering points outside its modules: %s", strings.Join(missing, ", "))
	}
	slices.Sort(refs)
	return w.b, slices.Compact(refs), nil
}

// readListedSection reads a listed section, framed as a bundle holds it
// (frameSection), whose modules link over the shared section's, shared. It
// decodes no module and reads no part: listedStd does as programs link
// them.
func readListedSection(framed []byte, shared *stdObjects) (k *listedStd, err error) {
	defer func() {
		if r := recover(); r != nil {
			k, err = nil, fmt.Errorf("reading the listed section: %v", r)
		}
	}()
	if shared == nil {
		return nil, errSharedNotDecoded
	}
	data, err := unframeSection(framed)
	if err != nil {
		return nil, err
	}
	r := &bundleReader{b: data}
	table := r.bytes()
	if r.err != nil {
		return nil, r.err
	}
	objects, err := readObjectTable(table, shared)
	if err != nil {
		return nil, err
	}
	k = &listedStd{objects: objects, needs: make([][]string, len(objects.recs)),
		parts: map[string]*listedPart{}, bySet: map[string]*linkedStd{}}
	if k.units = r.count(); k.units > len(objects.recs) {
		r.fail("unit count")
	}
	for i := range k.needs {
		k.needs[i] = r.strs()
	}
	for n := r.count(); n > 0 && r.err == nil; n-- {
		name, p := r.str(), &listedPart{}
		for n := r.count(); n > 0 && r.err == nil; n-- {
			at := r.uv()
			if at >= uint64(len(objects.recs)) {
				r.fail("module reference")
				break
			}
			p.refs = append(p.refs, int(at))
		}
		p.data = r.bytes()
		if r.err == nil && !programStdModules[name] {
			r.fail("part of " + name + ", which is no listed module")
		}
		k.parts[name] = p
	}
	if r.err == nil && len(r.b) != 0 {
		r.fail("trailing bytes")
	}
	if r.err == nil && len(k.parts) != len(programStdModules) {
		r.fail("a listed module has no part")
	}
	if r.err != nil {
		return nil, r.err
	}
	return k, nil
}

// part is the part of the listed module name, read when first asked for:
// once the stdlib has built the module, and the modules the part points
// into are decoded.
func (k *listedStd) part(name string) (*listedPart, error) {
	p := k.parts[name]
	if p.data == nil {
		return p, nil
	}
	var badFile string
	file := stdSourceName(&badFile)
	r := &bundleReader{b: p.data}
	// mod is the module at a place in the table, one of the part's refs.
	mod := func(at uint64) *ir.Module {
		if r.err != nil || at >= uint64(len(k.objects.recs)) {
			return nil
		}
		return k.objects.recs[at].mod
	}
	byName := stdDeclsByName()
	for n := r.count(); n > 0 && r.err == nil; n-- {
		at := int(r.uv())
		s := LiteralSite{Path: file(r.str()), Line: int(r.uv()), Col: int(r.uv()), EndLine: int(r.uv()), EndCol: int(r.uv()), Text: r.str()}
		if m, i := mod(r.uv()), r.uv(); m != nil && i < uint64(len(m.Cells())) {
			s.Cell = m.Cells()[i]
		} else {
			r.fail("cell reference")
		}
		if v := r.uv(); v > 0 {
			if m, i := mod(v-1), r.uv(); m != nil && i < uint64(len(m.Funcs())) {
				s.Render = m.Funcs()[i]
			} else {
				r.fail("function reference")
			}
		}
		s.Locale, s.Currency, s.Checked, s.Plain, s.Tag = r.bool1(), r.bool1(), r.bool1(), r.bool1(), r.str()
		s.Statics = r.strs()
		for n := r.count(); n > 0 && r.err == nil; n-- {
			s.Slots = append(s.Slots, SlotPos{Line: int(r.uv()), Col: int(r.uv())})
		}
		if check := r.str(); check != "" {
			fd, ok := byName[check].(*ast.FuncDef)
			if !ok {
				r.fail("check declaration " + check)
			}
			s.Check = fd
		}
		s.CheckName, s.CheckLine, s.CheckCol = r.str(), int(r.uv()), int(r.uv())
		p.literals = append(p.literals, placed[LiteralSite]{at, s})
	}
	for n := r.count(); n > 0 && r.err == nil; n-- {
		p.unsupported = append(p.unsupported, placed[Unsupported]{int(r.uv()), Unsupported{Construct: r.str(), File: file(r.str()),
			Line: int(r.uv()), Col: int(r.uv()), Detail: r.str()}})
	}
	for n := r.count(); n > 0 && r.err == nil; n-- {
		p.masked = append(p.masked, placed[Suppression]{int(r.uv()), Suppression{File: file(r.str()), Line: int(r.uv())}})
	}
	nodes := programStdModuleNodes()[name]
	for n := r.count(); n > 0 && r.err == nil; n-- {
		i := r.uv()
		if i >= uint64(len(nodes)) {
			r.fail("impl block reference")
			break
		}
		b, ok := nodes[i].(*ast.ImplBlock)
		if !ok {
			r.fail("impl block reference")
			break
		}
		p.refused = append(p.refused, b)
	}
	for n := r.count(); n > 0 && r.err == nil; n-- {
		at := int(r.uv())
		iface, ok := r.typeSpelling().(*analysis.InterfaceType)
		if !ok {
			r.fail("an ask's interface")
			break
		}
		a := keptDispatchAsk{module: name, iface: iface, method: int(r.uv())}
		for n := r.count(); n > 0 && r.err == nil; n-- {
			a.args = append(a.args, r.typeSpelling())
		}
		p.asks = append(p.asks, placed[keptDispatchAsk]{at, a})
	}
	if r.err == nil && len(r.b) != 0 {
		r.fail("trailing bytes")
	}
	if r.err != nil {
		return nil, fmt.Errorf("std/%s: %w", name, r.err)
	}
	if badFile != "" {
		return nil, fmt.Errorf("the listed section names %s, which is not a std file", badFile)
	}
	p.data = nil
	return p, nil
}

// typeSpelling writes t as its spelling (analysis.AppendTypeSpelling).
func (w *bundleWriter) typeSpelling(t analysis.Type) error {
	b, err := analysis.AppendTypeSpelling(nil, t)
	if err != nil {
		return err
	}
	w.str(string(b))
	return nil
}

// typeSpelling reads a type typeSpelling wrote, its declared types read
// from the std modules this process has built (stdDeclaredType).
func (r *bundleReader) typeSpelling() analysis.Type {
	b := r.bytes()
	if r.err != nil {
		return nil
	}
	t, rest, err := analysis.ReadTypeSpelling(b, stdDeclaredType)
	if err != nil || len(rest) != 0 {
		r.fail("a type's spelling")
		return nil
	}
	return t
}

// stdDeclaredType is the type the std module whose file's origin is origin
// declares as name, or nil when this process has built no such module or
// it declares no such type.
func stdDeclaredType(origin, name string) analysis.Type {
	for _, fa := range std.Shared().Files {
		if fa != nil && fa.Origin == origin {
			sym := fa.ModuleScope.LookupLocal(name)
			if sym == nil {
				return nil
			}
			switch sym.Type.(type) {
			case *analysis.StructType, *analysis.EnumType, *analysis.DistinctType, *analysis.InterfaceType, *analysis.PrimitiveType:
				return sym.Type
			}
			return nil
		}
	}
	return nil
}

// stdDeclsByName is every std declaration by its name: stdLinkNames
// inverted.
func stdDeclsByName() map[string]ast.Node {
	return stdNames().byName()
}

// sortedModules is the index's modules in package order: the order GenerateIR
// links them in, with an edited module's own lowering last (relowered).
func (x *stdlibIndex) sortedModules() []*ir.Module {
	pkgs := make([]string, 0, len(x.irModules))
	for pkg := range x.irModules {
		pkgs = append(pkgs, pkg)
	}
	sort.Strings(pkgs)
	mods := make([]*ir.Module, len(pkgs))
	for i, pkg := range pkgs {
		mods[i] = x.irModules[pkg]
	}
	if x.relowered != nil {
		mods = append(mods, x.relowered)
	}
	return mods
}
