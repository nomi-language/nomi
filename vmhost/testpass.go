package vmhost

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"fmt"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/artifactcache"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/progcache"
	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/rt"
)

// Stored passes: `nomi test` does not run again a case with no effects
// whose code has not changed since it passed. How, and why that is safe,
// is the package doc's "Stored passes".

// RunPolicy says which of a file's cases Test runs when the program uses
// stored passes (UseStoredPasses).
type RunPolicy uint8

const (
	// RunChangedOrEffects runs every case but a pure one whose code is a
	// stored pass's: `nomi test`'s default.
	RunChangedOrEffects RunPolicy = iota
	// RunAll runs every case (`--all`).
	RunAll
	// RunChanged runs only the cases whose code no stored pass holds,
	// those with effects too (`--changed`).
	RunChanged
)

// passesKind names the record of a program's stored passes, beside its
// load's.
const passesKind = "passes"

// passScheme is the version of what a fingerprint holds. It moves whenever
// caseFingerprint's contents do, so no pass stored under an older scheme
// matches.
const passScheme = 1

// UseStoredPasses makes Test read and write the stored passes of c's
// program under policy. c is the cache p was read from or kept in; a nil
// c, a program with a debugger, and a stdlib module's cases use none.
func (p *Program) UseStoredPasses(c *Cache, policy RunPolicy) {
	if c == nil || c.kind != loadKind || p.prog.Entry().Path != c.path {
		return
	}
	p.passes = &passStore{cache: c, policy: policy}
}

// passStore is what Test reads and writes of a program's stored passes.
type passStore struct {
	cache  *Cache
	policy RunPolicy
	entry  *progcache.Entry
	// was is the record as read, now what Test will write, each by case
	// name.
	was, now map[string]storedPass
	sums     *vm.CodeSums
}

// storedPass is one case's stored pass.
type storedPass struct {
	sum   [32]byte
	count CaseCount
	parts []vm.CodePart
}

// open reads the record, once.
func (s *passStore) open() {
	if s.entry != nil {
		return
	}
	s.entry = s.cache.entry.Sibling(passesKind)
	s.was = decodePasses(s.entry.Payload())
	s.now = make(map[string]storedPass, len(s.was))
	for name, pass := range s.was {
		s.now[name] = pass
	}
	s.sums = vm.NewCodeSums()
}

// caseFingerprint is the sum a stored pass of c is held to: the fingerprint
// scheme and the compiler's identity (so a new build of nomi, its std
// and its VM included, runs every case again), the case's name, the
// settings of its group and its run that change what it does (a virtual
// clock, the time it may take) and of its program (the locales whose data
// its machine reads), and its code, the parts of its walk: each function
// it can run, by key, with its sum without positions and the lines of its
// assertions whose failure is a value (vm.CodePart).
func (p *Program) caseFingerprint(c ir.TestCase, parts []vm.CodePart) [32]byte {
	h := sha256.New()
	var buf [binary.MaxVarintLen64]byte
	num := func(v int64) { h.Write(buf[:binary.PutVarint(buf[:], v)]) }
	str := func(s string) {
		num(int64(len(s)))
		h.Write([]byte(s))
	}
	num(passScheme)
	str(artifactcache.CompilerID())
	str(c.Name())
	if c.Group().VirtualClock {
		num(1)
	} else {
		num(0)
	}
	num(int64(p.testTimeout))
	num(int64(len(p.locales)))
	for _, l := range p.locales {
		str(l)
	}
	str(p.source)
	num(int64(len(parts)))
	for _, part := range parts {
		str(part.Key)
		h.Write(part.Sum[:])
		num(int64(len(part.Lines)))
		for _, l := range part.Lines {
			num(int64(l))
		}
	}
	var out [32]byte
	h.Sum(out[:0])
	return out
}

// decide is how a case named name, whose fingerprint is sum and whose walk
// is reach, is decided (one of rt's Decided constants): rt.DecidedUnchanged
// when a stored pass holds sum and the policy lets an unchanged case with
// reach's effects go unrun, with that pass; otherwise why it runs, with
// what a pass of it would store.
func (s *passStore) decide(name string, sum [32]byte, reach vm.CaseReach) (storedPass, string) {
	now := storedPass{sum: sum, parts: reach.Parts}
	pass, ok := s.was[name]
	switch {
	case s.policy == RunAll:
		return now, rt.DecidedAll
	case len(reach.Effects) > 0 && s.policy != RunChanged:
		s.entry.Logf("%s: ran: it has effects (%s)", name, reach.Effects[0])
		return now, rt.DecidedEffects
	case !ok:
		s.entry.Logf("%s: ran: no stored pass", name)
		return now, rt.DecidedNew
	case pass.sum != sum:
		why, moved := partsDiffer(pass.parts, reach.Parts)
		s.entry.Logf("%s: ran: %s", name, why)
		if moved {
			return now, rt.DecidedMoved
		}
		return now, rt.DecidedChanged
	}
	s.entry.Logf("%s: unchanged", name)
	return pass, rt.DecidedUnchanged
}

// partsDiffer says what differs between a stored pass's parts and a case's
// parts now, for NOMI_DEBUG_ARTIFACT_CACHE: the first function whose code
// changed, came or went, or the settings when the parts are the same.
// moved says only the lines of assertions whose failure is a value differ.
func partsDiffer(was, now []vm.CodePart) (why string, moved bool) {
	byKey := func(parts []vm.CodePart) map[string][]vm.CodePart {
		out := map[string][]vm.CodePart{}
		for _, p := range parts {
			out[p.Key] = append(out[p.Key], p)
		}
		return out
	}
	before, after := byKey(was), byKey(now)
	var keys []string
	for k := range after {
		keys = append(keys, k)
	}
	for k := range before {
		if _, ok := after[k]; !ok {
			keys = append(keys, k)
		}
	}
	slices.Sort(keys)
	movedIn := ""
	for _, k := range keys {
		a, b := before[k], after[k]
		switch {
		case len(a) == 0:
			return fmt.Sprintf("its code now reaches %s", partName(k)), false
		case len(b) == 0:
			return fmt.Sprintf("its code no longer reaches %s", partName(k)), false
		case !slices.EqualFunc(a, b, func(x, y vm.CodePart) bool { return x.Sum == y.Sum }):
			return fmt.Sprintf("the code of %s changed", partName(k)), false
		case movedIn == "" && !slices.EqualFunc(a, b, func(x, y vm.CodePart) bool { return slices.Equal(x.Lines, y.Lines) }):
			movedIn = k
		}
	}
	if movedIn != "" {
		return fmt.Sprintf("an assertion in %s, whose failure is a value, moved", partName(movedIn)), true
	}
	return "its settings changed (its name, its group's clock, --timeout, the locales or the compiler)", false
}

// partName is a part's key as a reader reads it.
func partName(key string) string {
	return strings.TrimLeft(key, "\x00\x01")
}

// keep stores pass as c's, and forget drops c's stored pass.
func (s *passStore) keep(name string, pass storedPass) { s.now[name] = pass }
func (s *passStore) forget(name string)                { delete(s.now, name) }

// store writes the record when it changed, holding only the cases names
// lists, the file's cases now.
func (s *passStore) store(names []string) {
	if s.entry == nil {
		return
	}
	for name := range s.now {
		if !slices.Contains(names, name) {
			delete(s.now, name)
		}
	}
	data := encodePasses(s.now)
	if bytes.Equal(data, encodePasses(s.was)) {
		return
	}
	s.entry.Store(nil, nil, data)
}

const (
	passesMagic   = "NOMIPASS"
	passesVersion = 1
)

// encodePasses writes passes by case name: a table of the distinct parts,
// then each case's name, sum, count and parts as indices into the table.
func encodePasses(passes map[string]storedPass) []byte {
	names := make([]string, 0, len(passes))
	for name := range passes {
		names = append(names, name)
	}
	slices.Sort(names)
	index := map[string]int{}
	var table []vm.CodePart
	partID := func(p vm.CodePart) string {
		return fmt.Sprintf("%s\x00%x\x00%v", p.Key, p.Sum, p.Lines)
	}
	for _, name := range names {
		for _, p := range passes[name].parts {
			if _, ok := index[partID(p)]; !ok {
				index[partID(p)] = len(table)
				table = append(table, p)
			}
		}
	}
	var b bytes.Buffer
	b.WriteString(passesMagic)
	putUvarint(&b, passesVersion)
	putUvarint(&b, uint64(len(table)))
	for _, p := range table {
		putString(&b, p.Key)
		b.Write(p.Sum[:])
		putUvarint(&b, uint64(len(p.Lines)))
		for _, l := range p.Lines {
			putUvarint(&b, uint64(l))
		}
	}
	putUvarint(&b, uint64(len(names)))
	for _, name := range names {
		pass := passes[name]
		putString(&b, name)
		b.Write(pass.sum[:])
		if pass.count.Subtests {
			b.WriteByte(1)
		} else {
			b.WriteByte(0)
		}
		putUvarint(&b, uint64(pass.count.Cases))
		putUvarint(&b, uint64(len(pass.parts)))
		for _, p := range pass.parts {
			putUvarint(&b, uint64(index[partID(p)]))
		}
	}
	return b.Bytes()
}

// decodePasses reads what encodePasses wrote, or nothing from a record that
// is missing or does not read.
func decodePasses(data []byte) map[string]storedPass {
	out := map[string]storedPass{}
	if !bytes.HasPrefix(data, []byte(passesMagic)) {
		return out
	}
	r := bytes.NewReader(data[len(passesMagic):])
	bad := false
	uv := func() uint64 {
		v, err := binary.ReadUvarint(r)
		if err != nil {
			bad = true
		}
		return v
	}
	read := func(n uint64) []byte {
		if bad || n > uint64(r.Len()) {
			bad = true
			return nil
		}
		buf := make([]byte, n)
		_, _ = r.Read(buf)
		return buf
	}
	sum := func() (s [32]byte) {
		copy(s[:], read(32))
		return s
	}
	if uv() != passesVersion {
		return map[string]storedPass{}
	}
	n := uv()
	if bad || n > uint64(r.Len()) {
		return map[string]storedPass{}
	}
	table := make([]vm.CodePart, 0, n)
	for i := uint64(0); i < n && !bad; i++ {
		p := vm.CodePart{Key: string(read(uv())), Sum: sum()}
		lines := uv()
		if lines > uint64(r.Len()) {
			bad = true
			break
		}
		for j := uint64(0); j < lines; j++ {
			p.Lines = append(p.Lines, int(uv()))
		}
		table = append(table, p)
	}
	cases := uv()
	for i := uint64(0); i < cases && !bad; i++ {
		name := string(read(uv()))
		pass := storedPass{sum: sum()}
		flag := read(1)
		pass.count.Subtests = len(flag) == 1 && flag[0] == 1
		pass.count.Cases = int(uv())
		parts := uv()
		if parts > uint64(r.Len()) {
			bad = true
			break
		}
		for j := uint64(0); j < parts; j++ {
			k := uv()
			if k >= uint64(len(table)) {
				bad = true
				break
			}
			pass.parts = append(pass.parts, table[k])
		}
		out[name] = pass
	}
	if bad || r.Len() != 0 {
		return map[string]storedPass{}
	}
	return out
}
