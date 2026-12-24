package irbuild

import (
	"bytes"
	"fmt"
	"maps"
	"os"
	"os/exec"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/artifactcache"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/std"
)

// sharedObjectsForTest is the shared std modules this process decodes from
// its bundle.
func sharedObjectsForTest() *stdObjects {
	stdlibLowering()
	return stdBundleState.objects
}

// readListedForTest reads this process's bundle's listed section again, over
// its shared modules, with none of its own decoded.
func readListedForTest(t *testing.T, shared *stdObjects) *listedStd {
	t.Helper()
	keptListedStd()
	framed := stdBundleState.listed
	if framed == nil {
		// This process lowered the section and wrote it to the cache.
		data, err := os.ReadFile(stdBundleState.path)
		if err != nil {
			t.Fatal(err)
		}
		if _, framed, err = splitStdBundle(data); err != nil {
			t.Fatal(err)
		}
	}
	k, err := readListedSection(framed, shared)
	if err != nil {
		t.Fatal(err)
	}
	return k
}

// listedClosure is the places in k's table of the modules a program that
// reaches names links, and of those with every module they depend on at any
// depth.
func listedClosure(k *listedStd, names ...string) (links, closed map[int]bool) {
	links, closed = map[int]bool{}, map[int]bool{}
	var visit func(at int)
	visit = func(at int) {
		if closed[at] {
			return
		}
		closed[at] = true
		for _, d := range k.objects.recs[at].deps {
			visit(d)
		}
	}
	for at, needs := range k.needs {
		reached := true
		for _, n := range needs {
			reached = reached && slices.Contains(names, n)
		}
		if reached {
			links[at] = true
			visit(at)
		}
	}
	for _, name := range names {
		for _, at := range k.parts[name].refs {
			visit(at)
		}
	}
	return links, closed
}

// decodedPlaces is the places in k's table of the modules decoded.
func decodedPlaces(k *listedStd) map[int]bool {
	out := map[int]bool{}
	for i, rec := range k.objects.recs {
		if rec.decoded {
			out[i] = true
		}
	}
	return out
}

// TestStdBundle_ListedDecodesWhatAProgramLinks links sets of listed modules
// from a listed section read afresh, and counts the modules it decodes.
// Reading the section decodes none. std/fs alone decodes the modules it
// links and what they depend on, fewer than the section holds. A second set
// that shares modules with the first decodes the difference, and holds the
// same modules and symbols for what they share. A set linked again decodes
// nothing.
func TestStdBundle_ListedDecodesWhatAProgramLinks(t *testing.T) {
	k := readListedForTest(t, sharedObjectsForTest())
	all := len(k.objects.recs)
	count := func() int {
		n, _, _ := k.objects.decodedCounts()
		return n
	}
	if n := count(); n != 0 {
		t.Fatalf("reading the section decoded %d modules", n)
	}
	links, want := listedClosure(k, "fs")
	fs := k.restrict([]string{"fs"})
	first := count()
	if len(fs.mods) != len(links) || len(fs.units) != 1 {
		t.Errorf("std/fs links %d modules, %d of them units; its needs say %d and 1", len(fs.mods), len(fs.units), len(links))
	}
	if got := decodedPlaces(k); first != len(want) || !maps.Equal(got, want) {
		t.Errorf("linking std/fs decoded %d modules, %v; it links and depends on %d, %v",
			first, slices.Sorted(maps.Keys(got)), len(want), slices.Sorted(maps.Keys(want)))
	}
	if first == 0 || first >= all {
		t.Errorf("linking std/fs decoded %d of the section's %d modules", first, all)
	}
	_, both := listedClosure(k, "fs", "xml")
	maps.Copy(both, want)
	xml := k.restrict([]string{"fs", "xml"})
	second := count()
	if got := decodedPlaces(k); second != len(both) || !maps.Equal(got, both) {
		t.Errorf("then linking std/fs and std/xml left %d modules decoded, not the %d they depend on", second, len(both))
	}
	if second <= first || second >= all {
		t.Errorf("then linking std/fs and std/xml went from %d modules to %d, of %d", first, second, all)
	}
	in := map[*ir.Module]bool{}
	for _, m := range xml.mods {
		in[m] = true
	}
	for _, m := range fs.mods {
		if !in[m] {
			t.Errorf("std/fs and std/xml link another copy of %s than std/fs alone does", m.Name())
		}
	}
	for link, sym := range fs.defined {
		if xml.defined[link] != sym {
			t.Errorf("%s is another symbol linked with std/xml", link)
		}
	}
	if k.restrict([]string{"fs"}) != fs || count() != second {
		t.Errorf("linking std/fs again made it again (%d modules decoded, then %d)", second, count())
	}
	_, _, bytes := k.objects.decodedCounts()
	t.Logf("std/fs links %d modules and decodes %d of %d; std/xml with it, %d more (%d object bytes for both)",
		len(fs.mods), first, all, second-first, bytes)
}

// TestStdBundle_ListedLinksAsDecodedWhole links each listed module, with
// the listed modules it imports, from one section whose modules are
// decoded as the sets ask, and from one whose modules are all decoded
// first, and requires the same lowering: the same modules, each byte for
// byte as an object, the same names named and defined, and the same literal
// sites, refusals, suppressions, refused blocks and asks. The first section
// is also asked for the sets in the reverse order, so the modules that
// depend on others are asked for first and last.
func TestStdBundle_ListedLinksAsDecodedWhole(t *testing.T) {
	std.All()
	whole := readListedForTest(t, sharedObjectsForTest())
	if ls := whole.restrict(listedStdNames()); len(ls.mods) != len(whole.objects.recs) {
		t.Fatalf("every listed module together links %d of the section's %d modules", len(ls.mods), len(whole.objects.recs))
	}
	dump := func(k *listedStd, names []string) string {
		links, _ := listedClosure(k, names...)
		var needs [][]string
		for _, at := range slices.Sorted(maps.Keys(links)) {
			needs = append(needs, k.needs[at])
		}
		return listedDump(t, k.restrict(names), needs)
	}
	var sets [][]string
	for _, name := range listedStdNames() {
		set := []string{name}
		for _, d := range std.Shared().ModuleImports(name) {
			if programStdModules[d] {
				set = append(set, d)
			}
		}
		slices.Sort(set)
		sets = append(sets, slices.Compact(set))
	}
	lines := map[string]int{}
	for _, reverse := range []bool{false, true} {
		k := readListedForTest(t, sharedObjectsForTest())
		if reverse {
			slices.Reverse(sets)
		}
		for _, set := range sets {
			got, want := dump(k, set), dump(whole, set)
			if got != want {
				t.Errorf("std/%s decoded when asked for differs from it decoded with every module:\n%s",
					strings.Join(set, ", std/"), dumpDifference(got, want))
			}
			ls := k.restrict(set)
			lines["literals"] += len(ls.literals)
			lines["unsupported"] += len(ls.unsupported)
			lines["asks"] += len(ls.asks)
		}
	}
	if len(sets) != len(programStdModules) || lines["literals"] == 0 || lines["unsupported"] == 0 || lines["asks"] == 0 {
		t.Fatalf("compared %d sets with %v, so the comparison compared little", len(sets), lines)
	}
}

// TestStdBundle_ASharedModuleDecodedLaterLinksToTheListedSymbols decodes
// each listed module with a fresh read of both sections, then every shared
// module, and requires each linkage name that a decoded listed module and a
// shared one both write to be one symbol in both: which shared modules a
// process decodes after a listed one does not change what they link to
// (stdObjects.decodeRecords).
func TestStdBundle_ASharedModuleDecodedLaterLinksToTheListedSymbols(t *testing.T) {
	shared := sharedSectionForTest(t)
	entries := readListedForTest(t, sharedObjectsForTest()).objects.recs
	later, joined := 0, 0
	for at := range entries {
		base, err := readObjectTable(shared, nil)
		if err != nil {
			t.Fatal(err)
		}
		k := readListedForTest(t, base)
		if err := k.objects.decodeRecords(k.objects.recs[at : at+1]); err != nil {
			t.Fatal(err)
		}
		first, _, _ := base.decodedCounts()
		if err := base.decodeAll(); err != nil {
			t.Fatal(err)
		}
		all, _, _ := base.decodedCounts()
		later += all - first
		listed := map[string]*ir.Symbol{}
		for m := range k.objects.mods {
			for _, s := range ir.ModuleSymbols(m) {
				if s.Link() != "" {
					listed[s.Link()] = s
				}
			}
		}
		for m := range base.mods {
			for _, s := range ir.ModuleSymbols(m) {
				l := listed[s.Link()]
				if l == nil {
					continue
				}
				joined++
				if l != s {
					t.Errorf("%s: %s, which std's %s writes too, is another symbol there", entries[at].name, s.Link(), m.Name())
				}
			}
		}
	}
	t.Logf("%d listed modules, %d shared modules decoded after one, %d names written by both", len(entries), later, joined)
	if later == 0 || joined == 0 {
		t.Fatal("nothing was decoded later, or no name was shared, so nothing was tested")
	}
}

// TestStdBundle_ObjectsOverABaseLinkTheSameInAnyOrder holds the two rules of
// stdObjects.decodeRecords that std's own modules meet only by chance, over
// modules made here. Two listed modules define one function: whichever is
// asked for first, the earlier in the table keeps it. A listed module writes
// a name no module defines, as a dispatch symbol is, and so does a shared
// one that defines nothing the listed one calls: the shared module is
// decoded first, so both write one symbol.
func TestStdBundle_ObjectsOverABaseLinkTheSameInAnyOrder(t *testing.T) {
	// Every module is named for one std file, since a bundle names no other.
	file := std.Shared().SourcePath("uuid")
	at := ir.At(file, 1, 1)
	module := func(name string, defines, writes *ir.Symbol) *stdModuleRecord {
		m := ir.NewModule(file)
		if defines != nil {
			f := ir.NewFuncFor(at, defines)
			f.NewBlock(at, "entry").SetTerm(ir.NewReturnUnit(at))
			m.AddFunc(f)
		}
		if writes != nil {
			m.AddTestBoot(writes)
		}
		return &stdModuleRecord{name: name, mod: m}
	}
	encode := func(base *stdObjects, recs ...*stdModuleRecord) []byte {
		data, err := encodeObjectTable(recs, base)
		if err != nil {
			t.Fatal(err)
		}
		return data
	}
	read := func(data []byte, base *stdObjects) *stdObjects {
		o, err := readObjectTable(data, base)
		if err != nil {
			t.Fatal(err)
		}
		return o
	}
	const dispatched, twice = "std/x.Shown.show", "std/x.twice<Int>"
	shared := encode(nil,
		module("a", nil, ir.NewLinkedSymbol("show", dispatched)),
		module("b", ir.NewLinkedSymbol("b", "std/b.f"), nil))
	base := read(shared, nil)
	if err := base.decodeAll(); err != nil {
		t.Fatal(err)
	}
	section := encode(base,
		module("first", ir.NewLinkedSymbol("twice", twice), nil),
		module("second", ir.NewLinkedSymbol("twice", twice), nil),
		module("asks", nil, base.linker.Known(dispatched)))
	listed := func() *stdObjects { return read(section, read(shared, nil)) }

	o := listed()
	if err := o.decode("second"); err != nil {
		t.Fatal(err)
	}
	if a, b := o.byName["first"], o.byName["second"]; !a.decoded || len(a.mod.Funcs()) != 1 || len(b.mod.Funcs()) != 0 {
		t.Errorf("asked for alone, the second module that defines %s kept it", twice)
	}

	o = listed()
	if err := o.decode("asks"); err != nil {
		t.Fatal(err)
	}
	if n, _, _ := o.base.decodedCounts(); n != 1 || !o.base.byName["a"].decoded {
		t.Errorf("a module that writes %s decoded %d shared modules, not the one that writes it too", dispatched, n)
	}
	if err := o.base.decodeAll(); err != nil {
		t.Fatal(err)
	}
	if o.byName["asks"].mod.TestBoots()[0] != o.base.byName["a"].mod.TestBoots()[0] {
		t.Errorf("%s is one symbol in the shared module and another in the listed one", dispatched)
	}
}

// listedReachEnv names the listed module whose program the child of
// TestStdBundle_AProgramBuildsOnlyTheListedModulesItReaches lowers.
const listedReachEnv = "NOMI_IRBUILD_LISTED_REACH"

// TestStdBundle_AProgramBuildsOnlyTheListedModulesItReaches lowers a program
// that imports one listed module in a fresh process that builds the stdlib a
// module at a time and reads a cached bundle, and requires the stdlib to
// have built no listed module that neither the program nor a base module
// imports at some depth, and
// the process to have decoded part of the bundle's listed section and part
// of its shared one. The rest of this test binary builds the whole stdlib
// (std.All), so it is seen only in a child.
func TestStdBundle_AProgramBuildsOnlyTheListedModulesItReaches(t *testing.T) {
	programs := map[string]string{
		"uuid": "import std::uuid.Uuid\n\nfn main()\n    dbg Uuid.nil()\nend\n",
		"fs":   "import std::fs\n\nfn main()\n    dbg fs.read_text(\"notes.txt\")\nend\n",
		// Its part holds literal sites and asks at types of std/sql.
		"sql/testing": "import std::sql::testing.Fake\n\nfn log(fake: Fake) -> List<String>\n    Fake.log(fake)\nend\n\nfn main()\n    dbg 1\nend\n",
	}
	if name := os.Getenv(listedReachEnv); name != "" {
		p, err := AnalyzeSource("listedreach", programs[name])
		if err != nil {
			t.Fatalf("the program does not analyze: %v", err)
		}
		if _, _, err := GenerateIR(p); err != nil {
			t.Fatalf("the program does not lower: %v", err)
		}
		if stdBundleState.listed == nil {
			t.Skip("this child lowered the listed section, which builds every module, and wrote it for the next")
		}
		// Every stdlib holds the base modules and what they import.
		reach := append(std.BaseModules(), name)
		for _, m := range slices.Clone(reach) {
			reach = append(reach, std.Shared().ModuleImports(m)...)
		}
		built := 0
		for _, m := range listedStdNames() {
			switch reached := slices.Contains(reach, m); {
			case std.Shared().Files[m] == nil && reached:
				t.Errorf("std/%s is not built", m)
			case std.Shared().Files[m] == nil:
			case !reached:
				t.Errorf("a program importing std/%s built std/%s", name, m)
			default:
				built++
			}
		}
		if built > len(programStdModules)/2 {
			t.Errorf("std/%s reaches %d listed modules, so its program is not a small one", name, built)
		}
		listed, _, listedBytes := keptListedStd().objects.decodedCounts()
		shared, _, sharedBytes := StdObjectsDecodedForTest()
		every, err := readObjectTable(stdBundleState.shared, nil)
		if err != nil {
			t.Fatal(err)
		}
		if err := every.decodeAll(); err != nil {
			t.Fatal(err)
		}
		all := len(keptListedStd().objects.recs)
		allShared, _, _ := every.decodedCounts()
		if listed == 0 || listed >= all || shared >= allShared {
			t.Errorf("decoded %d of %d listed modules and %d of %d shared ones", listed, all, shared, allShared)
		}
		fmt.Printf("std/%s: %d of %d listed modules built; %d of %d objects of the listed section decoded (%d bytes) and %d of %d of the shared one (%d bytes)\n",
			name, built, len(programStdModules), listed, all, listedBytes, shared, allShared, sharedBytes)
		return
	}
	cache := t.TempDir()
	run := func(name string) []byte {
		cmd := exec.Command(os.Args[0], "-test.run=^TestStdBundle_AProgramBuildsOnlyTheListedModulesItReaches$", "-test.count=1", "-test.v")
		cmd.Env = append(os.Environ(), listedReachEnv+"="+name, stdLoadChildEnv+"=1", artifactcache.RootEnv+"="+cache)
		out, err := cmd.CombinedOutput()
		if err != nil {
			t.Fatalf("std/%s: the child failed: %v\n%s", name, err, out)
		}
		return out
	}
	// The first child finds no bundle and writes one.
	run("uuid")
	for _, name := range slices.Sorted(maps.Keys(programs)) {
		out := run(name)
		if !bytes.Contains(out, []byte("--- PASS")) {
			t.Fatalf("std/%s: the child compared nothing:\n%s", name, out)
		}
		t.Logf("%s", out)
	}
}
