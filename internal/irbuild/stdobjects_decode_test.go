package irbuild

import (
	"bytes"
	"crypto/sha256"
	"fmt"
	"io"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/artifactcache"
	"github.com/nomi-language/nomi/internal/expectation"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/vm"
)

// sharedSectionForTest is this process's bundle's shared section, which a
// process under go test always has (loadStdlibIndex encodes the lowering
// when it finds no bundle).
func sharedSectionForTest(t *testing.T) []byte {
	t.Helper()
	stdlibLowering()
	if stdBundleState.shared == nil {
		t.Fatal("this process has no std bundle's shared section")
	}
	return stdBundleState.shared
}

// TestStdObjects_AModuleDecodesWithWhatItNames decodes each shared module
// from a fresh read of the bundle's shared section and requires what was
// decoded to be the module and its dependencies at any depth, and to define
// every linkage name the decoded objects write that any module of the
// section defines, so a decoded module never calls into one that was not.
// It then decodes the modules one at a time in the reverse of the bundle's
// order, so each import cycle's members come before the modules they
// depend on, and requires every module to encode as it does decoded with
// all the others at once: which modules a process decodes first does not
// change a module.
func TestStdObjects_AModuleDecodesWithWhatItNames(t *testing.T) {
	shared := sharedSectionForTest(t)
	read := func() *stdObjects {
		o, err := readSharedSection(shared)
		if err != nil {
			t.Fatal(err)
		}
		return o
	}
	all := read()
	bodies, deps := 0, 0
	for _, rec := range all.recs {
		bodies += len(rec.body)
		deps += len(rec.deps)
	}
	t.Logf("the shared section: %d bytes, %d of them its table of contents (%d entries naming %d dependencies), which reading the bundle reads, and %d its bodies",
		len(shared), len(shared)-bodies, len(all.recs), deps, bodies)
	if err := all.decodeAll(); err != nil {
		t.Fatal(err)
	}
	defined := map[string]bool{}
	for link := range all.linkedFuncs {
		defined[link] = true
	}
	for link := range all.linkedCells {
		defined[link] = true
	}
	withDeps := 0
	for _, rec := range all.recs {
		o := read()
		if err := o.decode(rec.name); err != nil {
			t.Fatalf("std/%s does not decode on its own: %v", rec.name, err)
		}
		want := map[string]bool{}
		var close func(r *stdModuleRecord)
		close = func(r *stdModuleRecord) {
			if want[r.name] {
				return
			}
			want[r.name] = true
			for _, d := range r.deps {
				close(o.recs[d])
			}
		}
		close(o.byName[rec.name])
		if len(want) > 1 {
			withDeps++
		}
		got := map[string]bool{}
		mine := map[string]bool{}
		for _, r := range o.recs {
			if r.decoded {
				got[r.name] = true
			}
		}
		if !maps.Equal(got, want) {
			t.Errorf("decoding std/%s decoded %v, not it and its dependencies %v", rec.name, sortedKeys(got), sortedKeys(want))
		}
		for link := range o.linkedFuncs {
			mine[link] = true
		}
		for link := range o.linkedCells {
			mine[link] = true
		}
		for m := range o.mods {
			for _, s := range ir.ModuleSymbols(m) {
				if link := s.Link(); link != "" && defined[link] && !mine[link] {
					t.Errorf("decoding std/%s decoded a module that names %s, which a module it did not decode defines", rec.name, link)
				}
			}
		}
	}
	if withDeps == 0 {
		t.Fatal("no module has a dependency, so the closure was not tested")
	}
	one := read()
	for i := len(one.recs) - 1; i >= 0; i-- {
		if err := one.decode(one.recs[i].name); err != nil {
			t.Fatal(err)
		}
	}
	for i, rec := range one.recs {
		a, b := rec.mod, all.recs[i].mod
		if (a == nil) != (b == nil) {
			t.Errorf("std/%s has IR decoded one way and not the other", rec.name)
			continue
		}
		if a == nil {
			continue
		}
		ea, err := ir.EncodeObject(a)
		if err != nil {
			t.Fatal(err)
		}
		eb, err := ir.EncodeObject(b)
		if err != nil {
			t.Fatal(err)
		}
		if !bytes.Equal(ea, eb) {
			t.Errorf("std/%s decoded after the modules that depend on it differs from it decoded with every module", rec.name)
		}
	}
}

// decodeModeEnv names the mode a child of
// TestStdObjects_DecodedWhenNeededLowersAsAllDecoded lowers in ("eager",
// "lazy"), and decodeOutEnv the file it writes to.
const (
	decodeModeEnv = "NOMI_IRBUILD_DECODE_MODE"
	decodeOutEnv  = "NOMI_IRBUILD_DECODE_OUT"
	// decodeProgramsEnv is the directory the children unpack each stored
	// program into, the same for both, since a program's IR names its files.
	decodeProgramsEnv = "NOMI_IRBUILD_DECODE_PROGRAMS"
)

// decodeCaseEntry is goldenCaseEntry with a stored program unpacked under
// decodeProgramsEnv's directory, in a directory named by its place in the
// set, so both children's lowerings name the same files.
func decodeCaseEntry(c expectation.Case, root string, i int) (string, error) {
	entryName, _, _ := strings.Cut(c.ID, "@")
	if c.Source == "" {
		return filepath.Join(root, filepath.FromSlash(entryName)), nil
	}
	dir := filepath.Join(os.Getenv(decodeProgramsEnv), fmt.Sprint(i))
	if err := os.RemoveAll(dir); err != nil {
		return "", err
	}
	files, err := unpackGoldenArchive(c.Source, dir, root)
	if err != nil {
		return "", err
	}
	if files[entryName] == "" {
		return "", fmt.Errorf("the stored archive has no entry %s", entryName)
	}
	return files[entryName], nil
}

// TestStdObjects_DecodedWhenNeededLowersAsAllDecoded lowers every program
// irbuild.expect records in two fresh processes over one cached bundle: one
// decoding each shared module's object when it restores the module, as
// every process does, and one decoding them all when it reads the bundle
// (stdDecodeEagerly). The children build the stdlib a module at a time
// (stdLoadChildEnv), as a process outside this package's tests does, so
// the first decodes part of it.
//
// Each program's lowering must be the same in both: its own modules and the
// std instances and listed modules it links, each as an object, and the
// declarations the walk from its own functions finds no body for (none,
// for a program that lowers). That walk is the one a built image keeps
// (vm.PruneImage), and it holds every shared std function the program
// calls, so a read that missed a module the first process had not decoded
// would show there. Each function of the image the first process links
// must be one the second's has, with the same bytes. The second's may hold
// more: a call through an interface reaches the impls of every linked
// module, and it links modules whose types the program cannot hold, since
// the stdlib never built them for it (the log counts those programs and
// functions).
func TestStdObjects_DecodedWhenNeededLowersAsAllDecoded(t *testing.T) {
	if mode := os.Getenv(decodeModeEnv); mode != "" {
		decodeModeChild(t, mode)
		return
	}
	if testing.Short() {
		t.Skip("lowers every irbuild.expect program twice; -short")
	}
	cache, programs := t.TempDir(), t.TempDir()
	run := func(mode string) (head string, records map[string]*decodeRecord) {
		out := filepath.Join(t.TempDir(), "lowerings")
		cmd := exec.Command(os.Args[0], "-test.run=^TestStdObjects_DecodedWhenNeededLowersAsAllDecoded$", "-test.count=1")
		cmd.Env = append(os.Environ(), decodeModeEnv+"="+mode, decodeOutEnv+"="+out,
			stdLoadChildEnv+"=1", artifactcache.RootEnv+"="+cache, decodeProgramsEnv+"="+programs)
		if b, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("the %s child failed: %v\n%s", mode, err, b)
		}
		data, err := os.ReadFile(out)
		if err != nil {
			t.Fatalf("the %s child wrote nothing: %v", mode, err)
		}
		head, body, _ := strings.Cut(string(data), "\n")
		records = map[string]*decodeRecord{}
		for _, line := range strings.Split(strings.TrimSuffix(body, "\n"), "\n") {
			rec := parseDecodeRecord(line)
			records[rec.id] = rec
		}
		return head, records
	}
	// The first child finds no bundle, lowers the stdlib and writes it with
	// its listed section; the two after read it.
	run("lazy")
	eagerHead, eager := run("eager")
	lazyHead, lazy := run("lazy")
	t.Logf("every module decoded: %s; decoded when needed: %s", eagerHead, lazyHead)
	if !strings.HasPrefix(eagerHead, "cache ") || !strings.HasPrefix(lazyHead, "cache ") {
		t.Fatalf("a child did not read the cached bundle (%q, %q)", eagerHead, lazyHead)
	}
	compared, refused, smaller, fewer := 0, 0, 0, 0
	for id, want := range eager {
		got, ok := lazy[id]
		if !ok {
			t.Errorf("%s: lowered with every module decoded and not with modules decoded when needed", id)
			continue
		}
		if got.lowering != want.lowering {
			t.Errorf("%s: lowered with modules decoded when needed it is %s, with every module decoded %s", id, got.lowering, want.lowering)
			continue
		}
		if got.lowering == "refused" {
			refused++
			continue
		}
		compared++
		for key, sum := range got.image {
			if want.image[key] != sum {
				t.Errorf("%s: the image with modules decoded when needed holds %q, which the image with every module decoded lacks or holds otherwise", id, key)
			}
		}
		if extra := len(want.image) - len(got.image); extra > 0 {
			smaller++
			fewer += extra
		}
	}
	if len(lazy) != len(eager) {
		t.Errorf("%d programs lowered with modules decoded when needed, %d with every module decoded", len(lazy), len(eager))
	}
	if compared < len(eager)/2 {
		t.Fatalf("compared %d of %d programs (%d refused by the front end); the enumeration is wrong", compared, len(eager), refused)
	}
	t.Logf("%d programs lower the same with modules decoded when needed and with every module decoded (%d refused by the front end alike); "+
		"with modules decoded when needed the image of %d holds %d functions fewer in all", compared, refused, smaller, fewer)
}

// decodeRecord is what a child of
// TestStdObjects_DecodedWhenNeededLowersAsAllDecoded wrote of one program:
// its lowering's sums and unretained declarations, or "refused", and the
// image its functions reach, each function's sum by its module and names.
type decodeRecord struct {
	id, lowering string
	image        map[string]string
}

// The fields of a record's line.
const (
	decodeFieldSep = "\t"
	decodeEntrySep = "\x1e"
	decodeKeySep   = "\x1f"
)

func parseDecodeRecord(line string) *decodeRecord {
	fields := strings.Split(line, decodeFieldSep)
	rec := &decodeRecord{id: fields[0], image: map[string]string{}}
	if len(fields) > 1 {
		rec.lowering = fields[1]
	}
	if len(fields) > 2 && fields[2] != "" {
		for _, entry := range strings.Split(fields[2], decodeEntrySep) {
			key, sum, _ := strings.Cut(entry, "=")
			rec.image[key] = sum
		}
	}
	return rec
}

// decodeModeChild lowers every program irbuild.expect records and writes a
// line naming where its bundle came from and what the first program and
// then all of them decoded, then a record's line per program.
func decodeModeChild(t *testing.T, mode string) {
	stdDecodeEagerly = mode == "eager"
	set := goldenSet(t, irbuildGoldenPopulation)
	root, err := expectation.Root()
	if err != nil {
		t.Fatal(err)
	}
	objects := newFuncObjects()
	var lines []string
	first := ""
	for i, c := range set.Cases {
		path, err := decodeCaseEntry(c, root, i)
		if err != nil {
			t.Fatalf("%s: %v", c.ID, err)
		}
		p, err := Analyze(path)
		if err != nil {
			lines = append(lines, c.ID+decodeFieldSep+"refused")
			continue
		}
		res, _, err := GenerateIR(p)
		if err != nil {
			lines = append(lines, c.ID+decodeFieldSep+fmt.Sprintf("error %q", err.Error()))
			continue
		}
		if first == "" {
			m, _, _ := StdObjectsDecodedForTest()
			first = fmt.Sprintf("%d modules after the first program", m)
		}
		line, err := decodeRecordLine(c.ID, res, objects)
		if err != nil {
			t.Fatalf("%s: %v", c.ID, err)
		}
		lines = append(lines, line)
	}
	m, f, b := StdObjectsDecodedForTest()
	head := fmt.Sprintf("%s %s, %d modules (%d functions, %d bytes) after all", stdBundleState.from, first, m, f, b)
	data := head + "\n" + strings.Join(lines, "\n") + "\n"
	if err := os.WriteFile(os.Getenv(decodeOutEnv), []byte(data), 0o644); err != nil {
		t.Fatal(err)
	}
}

// decodeRecordLine is res's record: the sums of its own modules and of the
// modules it links after the shared stdlib's, each as an object, the
// declarations the walk from its own functions finds no body for, and each
// function of the image that walk keeps.
func decodeRecordLine(id string, res *Result, objects funcObjects) (string, error) {
	sum := func(mods []*ir.Module) (string, error) {
		h := sha256.New()
		for _, m := range mods {
			obj, err := ir.EncodeObject(m)
			if err != nil {
				return "", err
			}
			fmt.Fprintf(h, "%d:", len(obj))
			h.Write(obj)
		}
		return fmt.Sprintf("%x", h.Sum(nil)[:6]), nil
	}
	own, err := sum(res.IR)
	if err != nil {
		return "", err
	}
	linked, err := sum(res.irLibraries[res.sharedStd:])
	if err != nil {
		return "", err
	}
	lowering := "own " + own + " linked " + linked
	var image []string
	if len(res.IR) > 0 {
		var roots []*ir.Func
		for _, m := range res.IR {
			roots = append(roots, m.Funcs()...)
		}
		mods := res.IRModules()
		_, unretained := vm.NewProgram(res.IR[0], mods[1:], io.Discard).Reached(roots, nil)
		for _, u := range unretained {
			lowering += " unretained " + u.Name
		}
		_, pruned := vm.PruneImage(res.IR[0], mods, roots, nil)
		seen := map[string]int{}
		for _, m := range pruned {
			for _, f := range m.Funcs() {
				data, err := objects.lowered(f)
				if err != nil {
					return "", err
				}
				key := m.Name() + decodeKeySep + f.Sym().Name() + decodeKeySep + f.Sym().Link()
				seen[key]++
				if n := seen[key]; n > 1 {
					key += fmt.Sprintf("%s%d", decodeKeySep, n)
				}
				image = append(image, fmt.Sprintf("%s=%x", key, sha256.Sum256(data))[:len(key)+13])
			}
		}
	}
	return id + decodeFieldSep + lowering + decodeFieldSep + strings.Join(image, decodeEntrySep), nil
}
