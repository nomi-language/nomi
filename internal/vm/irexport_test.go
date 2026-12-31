package vm_test

// THE CONFORMANCE SUITE OF AN ENGINE THAT READS THE IMAGE FORMAT, written to
// disk from the committed records.
//
// TestIRImage_Export runs the harness TestIRImage_DecodedProgramsMatchTheCommittedRecords
// runs, with vmLink replaced by a round trip that also writes the encoded
// image out. The machine runs the decoded image, so every case exported is one
// this VM printed the record from, over the same bytes. The same run counts
// the crossings into Go it makes (vmWatch, vm.Crossings), so a manifest says
// what the record calls beside what its code could. The README it writes
// (exportReadme) describes the layout; run it with
//
//	NOMI_EXPORT_IMAGES=<an empty directory> go test ./internal/vm -run '^TestIRImage_Export$' -count=1 -timeout 30m
//
// The images name source files as a built image does (ir.WithFileNames),
// with the repository's directory spelled `<root>` as the records spell it,
// so the tree is the same bytes from every checkout.

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/cldrdata"
	"github.com/nomi-language/nomi/internal/cldrfull"
	"github.com/nomi-language/nomi/internal/expectation"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/irbuild"
	"github.com/nomi-language/nomi/internal/rustengine"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/stdio"
	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/std"
)

// exportManifest is one record's manifest.json: what a runner needs that the
// image does not hold. exportReadme describes each field.
type exportManifest struct {
	ID            string        `json:"id"`
	Population    string        `json:"population"`
	Kind          string        `json:"kind"`
	FormatVersion int           `json:"format_version"`
	Pruned        bool          `json:"pruned"`
	WhyNotPruned  string        `json:"why_not_pruned,omitempty"`
	Images        []exportImage `json:"images"`
	Exit          int           `json:"exit"`
	// Cases is the record's N: a report's count of cases, or 1 for a tour
	// report whatever it counts.
	Cases int               `json:"cases"`
	Env   map[string]string `json:"env"`
	// Locales is nil when the program carries every locale.
	Locales      []string       `json:"locales"`
	SourceLocale string         `json:"source_locale"`
	Files        *exportFiles   `json:"files"`
	Display      *exportDisplay `json:"display"`
	Normalize    exportMask     `json:"normalize"`
	Hosts        []string       `json:"hosts"`
	Intrinsics   []string       `json:"intrinsics"`
	// CalledHosts and CalledIntrinsics are what the run that printed the
	// record called, a subset of Hosts and Intrinsics, or nil with the
	// reason in WhyNotCounted when another run may call something else.
	CalledHosts      []exportCall `json:"called_hosts"`
	CalledIntrinsics []exportCall `json:"called_intrinsics"`
	WhyNotCounted    string       `json:"why_not_counted,omitempty"`

	crossings vm.Crossings
}

// exportCall is one host function or intrinsic a run called, and how often.
type exportCall struct {
	Name  string `json:"name"`
	Calls int64  `json:"calls"`
}

// exportImage is one image a record's run opens, in the order it runs them.
type exportImage struct {
	rustengine.Image
	// Entry is the source file the image's entry module is named by.
	Entry string `json:"entry"`
	// Program is the image's program in the tree TestCheckExport (vmhost)
	// writes, by its id there.
	Program   string `json:"program"`
	Tests     int    `json:"tests"`
	Modules   int    `json:"modules"`
	Functions int    `json:"functions"`
}

// exportFiles is the in-memory file system a tour block runs over.
type exportFiles struct {
	Cwd   string   `json:"cwd"`
	Root  string   `json:"root"`
	Names []string `json:"names"`
}

// exportDisplay is the screen a tour block draws on (stdcanvas.TourScreen).
type exportDisplay struct {
	Ticks int `json:"ticks"`
}

// exportMask is what the record's text was masked with
// (expectation.Normalize).
type exportMask struct {
	Root string `json:"root"`
}

// exportEntry is one record's line of index.json.
type exportEntry struct {
	ID         string `json:"id"`
	Population string `json:"population"`
	Kind       string `json:"kind"`
	Exported   bool   `json:"exported"`
	Dir        string `json:"dir,omitempty"`
	Pruned     bool   `json:"pruned"`
	Hosts      int    `json:"hosts"`
	Intrinsics int    `json:"intrinsics"`
	// Counted says the manifest lists what the run called, and CalledHosts
	// and CalledIntrinsics count those names.
	Counted          bool   `json:"counted"`
	CalledHosts      int    `json:"called_hosts"`
	CalledIntrinsics int    `json:"called_intrinsics"`
	Reason           string `json:"reason,omitempty"`
}

type exportCount struct {
	Exported int `json:"exported"`
	Refused  int `json:"refused"`
}

type exportNeed struct {
	Name    string `json:"name"`
	Records int    `json:"records"`
}

// exportIndex is index.json.
type exportIndex struct {
	FormatVersion int                                `json:"format_version"`
	Totals        map[string]map[string]*exportCount `json:"totals"`
	Exported      int                                `json:"exported"`
	Refused       int                                `json:"refused"`
	// NotCounted counts the records whose manifests list no calls, NoHosts
	// those whose code reaches no host function, and CalledNoHosts those
	// whose run called none, NoHosts' among them.
	NotCounted       int           `json:"exported_not_counted"`
	NoHosts          int           `json:"exported_reaching_no_host"`
	CalledNoHosts    int           `json:"exported_calling_no_host"`
	Hosts            []exportNeed  `json:"hosts"`
	Intrinsics       []exportNeed  `json:"intrinsics"`
	CalledHosts      []exportNeed  `json:"called_hosts"`
	CalledIntrinsics []exportNeed  `json:"called_intrinsics"`
	AllLocales       []string      `json:"all_locales"`
	Records          []exportEntry `json:"records"`
}

// exporter writes the records one harness run reaches. The harness runs one
// record at a time: begin notes which, from the path resolver, and link,
// which is vmLink, writes that record's images as the harness opens them.
type exporter struct {
	t               *testing.T
	out, root       string
	intrinsics      map[string]bool
	population      string
	kind            string
	prune           bool
	path, blockRoot string
	// cur is the record running, and pending every record of this run, by id.
	cur     *exportManifest
	pending map[string]*exportManifest
	// label is the Label of the current record's images.
	label string
	// named is every file the current image names, by its name in the image.
	named map[string]string
	dirs  map[string]string
	index exportIndex
}

// TestIRImage_Export writes, for each record the bare harnesses reproduce,
// the image that reproduced it, the record's transcript and a manifest,
// under the directory NOMI_EXPORT_IMAGES names. A record the run does not
// reproduce exports nothing and is listed in index.json with the reason;
// TestIRImage_DecodedProgramsMatchTheCommittedRecords is what fails for one
// that should compare.
func TestIRImage_Export(t *testing.T) {
	out := os.Getenv("NOMI_EXPORT_IMAGES")
	if out == "" {
		t.Skip("writes every recorded program's image; set NOMI_EXPORT_IMAGES to an empty directory outside the repository")
	}
	root, err := expectation.Root()
	if err != nil {
		t.Fatal(err)
	}
	if !filepath.IsAbs(out) {
		t.Fatalf("NOMI_EXPORT_IMAGES=%s: name an absolute path", out)
	}
	if _, inside := pathUnder(root, out); inside {
		t.Fatalf("NOMI_EXPORT_IMAGES=%s is inside the repository", out)
	}
	if entries, err := os.ReadDir(out); err == nil && len(entries) > 0 {
		t.Fatalf("NOMI_EXPORT_IMAGES=%s is not empty", out)
	}
	t.Setenv("NOMI_RUNNER_CACHE_ROOT", t.TempDir())
	savedLink := vmLink
	defer func() { vmLink, vmEmbedded, vmWatch = savedLink, nil, nil }()
	defer vm.NoFastPaths()()
	x := &exporter{t: t, out: out, root: root, intrinsics: vm.Intrinsics(), dirs: map[string]string{},
		index: exportIndex{FormatVersion: ir.FormatVersion, Totals: map[string]map[string]*exportCount{},
			AllLocales: cldrfull.Full().Locales()}}
	vmLink = x.link
	vmWatch = func(m *vm.Machine) *vm.Machine { return x.cur.crossings.Watch(m) }

	for _, population := range []string{"corpus", "irbuild", "tour"} {
		recorded := x.records(population)
		ids, _, _, _ := candidateIDs(recorded)
		resolve := irbuildPath(root)
		if population != "irbuild" {
			resolve = vmPathResolver(t, population)
		}
		run := func(ids []string, prune bool) (*expectation.Set, map[string]string) {
			x.start(population, "program", prune)
			got, refused := vmSubsetOf(t, population, ids, x.resolver(resolve))
			return x.matching(recorded, got, refused)
		}
		// Pruned as `nomi build` ships it, and whole for a record the pruned
		// image does not reproduce.
		done, whyNot := run(ids, true)
		x.write(recorded, done, nil)
		whole, why := run(slices.Sorted(maps.Keys(whyNot)), false)
		x.write(recorded, whole, whyNot)
		done.Cases = append(done.Cases, whole.Cases...)
		for _, c := range recorded.Cases {
			switch _, exported := done.Lookup(c.ID); {
			case exported || c.Cases > 0:
				continue
			case why[c.ID] != "":
				x.refuse(c, why[c.ID])
			case c.Exit != 0:
				_, stderr := expectation.SplitTranscript(c.Transcript)
				first, _, _ := strings.Cut(stderr, "\n")
				x.refuse(c, fmt.Sprintf("not run: the record exits %d with a failure the command prints, not the machine: %s", c.Exit, first))
			default:
				x.refuse(c, "not run: the record is an empty transcript")
			}
		}
	}
	for _, population := range []string{"corpus", "failure", "irbuild", "tour", "stdlib"} {
		set := x.records(population)
		ids, recorded := reportShapedIDs(set)
		resolve := irbuildPath(root)
		if population != "irbuild" {
			resolve = vmReportPathResolver(t, population)
		}
		x.start(population, "report", false)
		got, refused := vmReportSubsetOf(t, population, ids, recorded, x.resolver(resolve))
		done, why := x.matching(set, got, refused)
		x.write(set, done, nil)
		for _, id := range slices.Sorted(maps.Keys(why)) {
			x.refuse(recorded[id], why[id])
		}
	}
	x.finish()
	t.Logf("exported %d records and refused %d; %d exported call no host function, and %d start tasks, so their calls are not counted: %s",
		x.index.Exported, x.index.Refused, x.index.CalledNoHosts, x.index.NotCounted, out)
}

// records is population's committed records as the harness compares them. An
// irbuild record spells its program's directory `<dir>` and counts no cases
// (internal/irbuild's golden_test.go), so each is put as the other
// populations put theirs: the directory by its path under `<root>`, and a
// report's cases counted. That is the entry's directory, so a program with
// files above it differs from its run and is refused.
func (x *exporter) records(population string) *expectation.Set {
	set, err := expectation.Load(population)
	if err != nil {
		x.t.Fatal(err)
	}
	if population != "irbuild" {
		return set
	}
	for i, c := range set.Cases {
		text := c.Transcript
		if c.Source == "" {
			entry, _, _ := strings.Cut(c.ID, "@")
			text = expectation.ExpandMarker(text, "<dir>", "<root>/"+path.Dir(entry), '/')
		}
		set.Cases[i] = expectation.NewCase(c.ID, c.Exit, reportCases(text), text)
		set.Cases[i].Source = c.Source
	}
	return set
}

// irbuildPath answers an irbuild record's program when it is a file of the
// repository, which the record's id names before its `@`.
func irbuildPath(root string) func(string) (string, bool) {
	return func(id string) (string, bool) {
		entry, _, _ := strings.Cut(id, "@")
		file := filepath.Join(root, filepath.FromSlash(entry))
		_, err := os.Stat(file)
		return file, err == nil
	}
}

func (x *exporter) start(population, kind string, prune bool) {
	x.population, x.kind, x.prune = population, kind, prune
	x.pending = map[string]*exportManifest{}
}

// resolver is resolve, noting the record each path is asked for, which is
// the one the harness runs next.
func (x *exporter) resolver(resolve func(string) (string, bool)) func(string) (string, bool) {
	return func(id string) (string, bool) {
		file, ok := resolve(id)
		m := &exportManifest{ID: id, Population: x.population, Kind: x.kind, FormatVersion: ir.FormatVersion,
			Pruned: x.prune, Env: map[string]string{}, Normalize: exportMask{Root: "<root>"}}
		x.cur, x.path, x.blockRoot, x.label = m, file, "", ""
		x.pending[id] = m
		if err := os.RemoveAll(x.dir(id)); err != nil {
			x.t.Fatal(err)
		}
		if data, staged := tourDataFiles.Load(file); staged {
			block := data.(tourData)
			x.blockRoot = block.root
			m.Files = &exportFiles{Cwd: path.Join(stdio.BlockRoot, block.dir), Root: stdio.BlockRoot,
				Names: append([]string{}, slices.Sorted(maps.Keys(block.files))...)}
			for name, text := range block.files {
				x.put(id, path.Join("files", name), []byte(text))
			}
			m.Display = &exportDisplay{Ticks: stdcanvas.TourTicks}
		} else if x.kind == "report" {
			x.label = x.imageName(file)
			if rel, ok := pathUnder(x.root, file); ok {
				x.label = "<root>/" + rel
			}
			// rt.RunTestsLabeled runs the cases under it (rt.DefaultTestEnv).
			m.Env["NOMI_ENV"] = "test"
		}
		return file, ok
	}
}

// link is vmLink: it encodes the program's modules as the record's next
// image, writes it, and answers the decoded image for the machine to run.
func (x *exporter) link(prog *irbuild.Program, entry *ir.Module, mods []*ir.Module) (*ir.Module, []*ir.Module, error) {
	m := x.cur
	main := entryMain(entry)
	// A tour report runs the block's program before its tests
	// (vmTourReportRun), from the block's entry alone.
	runMain := x.kind == "program" || x.blockRoot != "" && main != nil && len(m.Images) == 0
	if x.prune {
		roots, boots := mainRoots(entry)
		entry, mods = vm.PruneImage(entry, mods, roots, boots)
	}
	x.named = map[string]string{}
	m.Locales, m.SourceLocale = programLocaleNames(prog)
	image := ir.Image{Modules: mods, Entry: slices.Index(mods, entry), HasMain: main != nil}
	if m.Locales != nil {
		image.Locales = cldrfull.Select(cldrdata.Selection{Locales: m.Locales, Parts: cldrdata.AllParts, Source: m.SourceLocale})
	}
	im, data, err := roundTripImage(image, ir.WithFileNames(x.imageName))
	if err != nil {
		return nil, nil, err
	}
	for _, dir := range []string{x.root, x.blockRoot} {
		if dir != "" && bytes.Contains(data, []byte(dir)) {
			return nil, nil, errorString("the image names a directory of this machine's outside its file names")
		}
	}
	embedded, region, err := x.embedded(im.Files)
	if err != nil {
		return nil, nil, err
	}
	vmEmbedded = embedded

	img := exportImage{Image: rustengine.Image{File: rustengine.ImageFile(len(m.Images)), RunMain: runMain, Label: x.label},
		Entry: im.EntryModule().Name(), Modules: len(im.Modules)}
	img.Program = x.program(m, img.Entry)
	for _, mod := range im.Modules {
		img.Functions += len(mod.Funcs())
	}
	var roots []*ir.Func
	var boots []*ir.Symbol
	if runMain {
		roots, boots = mainRoots(im.EntryModule())
	}
	if x.kind == "report" {
		img.Tests = len(im.EntryModule().Tests())
		testRoots, testBoots := vm.TestRoots(im.EntryModule())
		roots, boots = append(roots, testRoots...), append(boots, testBoots...)
	}
	for _, name := range vm.ReachedCrossings(im.EntryModule(), im.Modules, roots, boots) {
		if x.intrinsics[name] {
			m.Intrinsics = append(m.Intrinsics, name)
		} else {
			m.Hosts = append(m.Hosts, name)
		}
	}
	m.Images = append(m.Images, img)
	x.put(m.ID, img.File, append(data, region...))
	return im.EntryModule(), im.Modules, nil
}

// program is the id TestCheckExport gives the program that starts at entry, the
// record's next image: a repository file's path, a module of std without its
// extension, and a tour block's page and line, with the file's name after them
// for one that is not the block's first.
func (x *exporter) program(m *exportManifest, entry string) string {
	switch {
	case m.Population == "stdlib":
		return strings.TrimSuffix(entry, ".nomi")
	case m.Population != "tour":
		return strings.TrimPrefix(entry, "<root>/")
	case len(m.Images) == 0:
		return "tour/" + m.ID
	}
	return "tour/" + m.ID + "/" + entry
}

// imageName is how an image names a source file: a std module as a built
// image names it (std.ImageName), a tour block's file by its path in the
// block, and a repository file under `<root>`, as a record spells it.
func (x *exporter) imageName(file string) string {
	name := filepath.Base(file)
	if stdName, ok := std.ImageName(file); ok {
		name = stdName
	} else if rel, ok := pathUnder(x.blockRoot, file); ok {
		name = rel
	} else if rel, ok := pathUnder(x.root, file); ok {
		name = "<root>/" + rel
	} else if !filepath.IsAbs(file) {
		name = filepath.ToSlash(file)
	}
	if x.named != nil {
		x.named[file] = name
	}
	return name
}

// pathUnder is file's slash-separated path from dir, when it is under dir by
// either spelling of it: as written, or with its symlinks resolved.
func pathUnder(dir, file string) (string, bool) {
	if dir == "" {
		return "", false
	}
	spellings := []string{dir}
	if resolved, err := filepath.EvalSymlinks(dir); err == nil {
		spellings = append(spellings, resolved)
	}
	for _, d := range spellings {
		if rel, err := filepath.Rel(d, file); err == nil && rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator)) {
			return filepath.ToSlash(rel), true
		}
	}
	return "", false
}

// imageEmbedded answers an image's embedded files from its files region, by
// their SHA-256.
type imageEmbedded map[string]rt.Bytes

func (s imageEmbedded) ReadEmbedded(f rt.EmbeddedFile) (rt.Bytes, error) {
	data, ok := s[f.Sum]
	if !ok {
		return "", errors.New("the image does not hold it")
	}
	return data, nil
}

// embedded is the files region of the image whose table is files, and the
// source a machine reads it through. Each file is among those the encoder
// asked imageName to name.
func (x *exporter) embedded(files []ir.FileEntry) (rt.EmbeddedSource, []byte, error) {
	source := imageEmbedded{}
	if len(files) == 0 {
		return source, nil, nil
	}
	for file := range x.named {
		data, err := os.ReadFile(file)
		if err != nil {
			continue
		}
		sum := sha256.Sum256(data)
		source[hex.EncodeToString(sum[:])] = rt.Bytes(data)
	}
	var region []byte
	for _, f := range files {
		data, ok := source[f.Sum]
		if !ok || int64(len(data)) != f.Size {
			return nil, nil, fmt.Errorf("no file the image names has the contents of its embedded file %s", f.Sum)
		}
		region = append(region, data...)
	}
	return source, region, nil
}

// matching splits a harness run into the records it reproduced and, by id,
// why it did not reproduce each other one, dropping what was written for
// those.
func (x *exporter) matching(recorded, got *expectation.Set, refused []string) (*expectation.Set, map[string]string) {
	done := &expectation.Set{Population: got.Population, What: got.What}
	why := map[string]string{}
	for _, r := range refused {
		id, reason, _ := strings.Cut(r, ": ")
		why[id] = reason
	}
	for _, c := range got.Cases {
		if diffs := recorded.CompareSubset(&expectation.Set{Cases: []expectation.Case{c}}); len(diffs) > 0 {
			why[c.ID] = "the run differs from the record: " + strings.Join(diffs, "\n")
			continue
		}
		done.Add(c)
	}
	for id := range why {
		if err := os.RemoveAll(x.dir(id)); err != nil {
			x.t.Fatal(err)
		}
	}
	return done, why
}

// write writes the transcript and the manifest of each record of done, with
// whyNot the reason its pruned image was not kept.
func (x *exporter) write(recorded, done *expectation.Set, whyNot map[string]string) {
	for _, c := range done.Cases {
		m := x.pending[c.ID]
		rec, _ := recorded.Lookup(c.ID)
		m.Exit, m.Cases, m.WhyNotPruned = rec.Exit, rec.Cases, whyNot[c.ID]
		if x.kind == "report" {
			m.WhyNotPruned = "a pruned module holds no test case (ir.Module.Pruned)"
		}
		m.Hosts, m.Intrinsics = distinct(m.Hosts), distinct(m.Intrinsics)
		calledHosts, calledIntrinsics := x.called(m)
		x.put(c.ID, "expected.txt", []byte(rec.Transcript))
		x.putJSON(filepath.Join(x.dir(c.ID), "manifest.json"), m)
		dir, _ := pathUnder(x.out, x.dir(c.ID))
		x.count().Exported++
		x.index.Exported++
		if len(m.Hosts) == 0 {
			x.index.NoHosts++
		}
		x.index.Hosts = need(x.index.Hosts, m.Hosts)
		x.index.Intrinsics = need(x.index.Intrinsics, m.Intrinsics)
		if m.WhyNotCounted != "" {
			x.index.NotCounted++
		}
		if len(m.Hosts) == 0 || m.WhyNotCounted == "" && len(calledHosts) == 0 {
			x.index.CalledNoHosts++
		}
		x.index.CalledHosts = need(x.index.CalledHosts, calledHosts)
		x.index.CalledIntrinsics = need(x.index.CalledIntrinsics, calledIntrinsics)
		x.index.Records = append(x.index.Records, exportEntry{ID: c.ID, Population: x.population, Kind: x.kind,
			Exported: true, Dir: dir, Pruned: m.Pruned, Hosts: len(m.Hosts), Intrinsics: len(m.Intrinsics),
			Counted: m.WhyNotCounted == "", CalledHosts: len(calledHosts), CalledIntrinsics: len(calledIntrinsics)})
	}
}

// taskStarts are the crossings that start a task: the intrinsics that land
// on spawnHost and startServingHost (internal/vm/taskscopes.go). What a
// program with two tasks calls, and how often, depends on how they
// interleave: a queue that is full in one run is not in the next.
var taskStarts = []string{"ConcurrentScope.start_serving?", "Task.spawn", "Task.spawn_with_timeout", "vm.task_start"}

// called writes what m's run called into m, sorted by name, and answers the
// names, or writes why another run may call something else and answers none.
// The reach walk covers every run, so a name it did not list fails the
// export.
func (x *exporter) called(m *exportManifest) (hosts, intrinsics []string) {
	m.CalledHosts, m.CalledIntrinsics = []exportCall{}, []exportCall{}
	calls := m.crossings.Calls()
	for _, name := range slices.Sorted(maps.Keys(calls)) {
		reached := m.Hosts
		if x.intrinsics[name] {
			reached = m.Intrinsics
			intrinsics = append(intrinsics, name)
			m.CalledIntrinsics = append(m.CalledIntrinsics, exportCall{Name: name, Calls: calls[name]})
		} else {
			hosts = append(hosts, name)
			m.CalledHosts = append(m.CalledHosts, exportCall{Name: name, Calls: calls[name]})
		}
		if !slices.Contains(reached, name) {
			x.t.Errorf("%s %s: the run called %s, which the reach walk did not list", m.Population, m.ID, name)
		}
	}
	for _, name := range taskStarts {
		if calls[name] > 0 {
			m.CalledHosts, m.CalledIntrinsics = nil, nil
			m.WhyNotCounted = "the run started a task (" + name + "), so its calls depend on how tasks interleave"
			return nil, nil
		}
	}
	return hosts, intrinsics
}

// refuse lists a record that exports nothing.
func (x *exporter) refuse(c expectation.Case, reason string) {
	if c.Source != "" {
		reason = "not run: the record stores its program as an archive, which only internal/irbuild's tests unpack"
	}
	x.count().Refused++
	x.index.Refused++
	x.index.Records = append(x.index.Records, exportEntry{ID: c.ID, Population: x.population, Kind: x.kind,
		Reason: expectation.Normalize(reason, x.root)})
}

func (x *exporter) count() *exportCount {
	kinds := x.index.Totals[x.population]
	if kinds == nil {
		kinds = map[string]*exportCount{}
		x.index.Totals[x.population] = kinds
	}
	if kinds[x.kind] == nil {
		kinds[x.kind] = &exportCount{}
	}
	return kinds[x.kind]
}

func distinct(names []string) []string {
	out := append([]string{}, names...)
	slices.Sort(out)
	return slices.Compact(out)
}

// need counts one more record for each of names.
func need(counts []exportNeed, names []string) []exportNeed {
	for _, name := range names {
		i := slices.IndexFunc(counts, func(n exportNeed) bool { return n.Name == name })
		if i < 0 {
			i, counts = len(counts), append(counts, exportNeed{Name: name})
		}
		counts[i].Records++
	}
	return counts
}

// dir is a record's directory. Two ids that a file system would give one
// directory fail the export.
func (x *exporter) dir(id string) string {
	dir := filepath.Join(x.out, x.population, x.kind+"s", strings.NewReplacer("/", "__", ":", "_").Replace(id))
	folded := strings.ToLower(dir)
	if other, taken := x.dirs[folded]; taken && other != id {
		x.t.Fatalf("%s and %s would be exported to one directory", other, id)
	}
	x.dirs[folded] = id
	return dir
}

// put writes one file of a record, at the slash-separated name.
func (x *exporter) put(id, name string, data []byte) {
	if !filepath.IsLocal(filepath.FromSlash(name)) {
		x.t.Fatalf("%s: a file named %s would be written outside the record", id, name)
	}
	x.putFile(filepath.Join(x.dir(id), filepath.FromSlash(name)), data)
}

func (x *exporter) putFile(file string, data []byte) {
	if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
		x.t.Fatal(err)
	}
	if err := os.WriteFile(file, data, 0o644); err != nil {
		x.t.Fatal(err)
	}
}

func (x *exporter) putJSON(file string, v any) {
	if err := rustengine.WriteJSON(file, v); err != nil {
		x.t.Fatal(err)
	}
}

// finish writes index.json and the README.
func (x *exporter) finish() {
	for _, counts := range [][]exportNeed{x.index.Hosts, x.index.Intrinsics, x.index.CalledHosts, x.index.CalledIntrinsics} {
		sort.Slice(counts, func(i, j int) bool {
			if counts[i].Records != counts[j].Records {
				return counts[i].Records > counts[j].Records
			}
			return counts[i].Name < counts[j].Name
		})
	}
	sort.SliceStable(x.index.Records, func(i, j int) bool {
		a, b := x.index.Records[i], x.index.Records[j]
		if a.Population != b.Population {
			return a.Population < b.Population
		}
		if a.Kind != b.Kind {
			return a.Kind < b.Kind
		}
		return a.ID < b.ID
	})
	x.putJSON(filepath.Join(x.out, "index.json"), x.index)
	x.putFile(filepath.Join(x.out, "README.md"), []byte(fmt.Sprintf(exportReadme, ir.FormatVersion)))
}

// exportReadme is the README of an export; its verb is ir.FormatVersion.
const exportReadme = `# Nomi IR images with the output each must print

Written by TestIRImage_Export (internal/vm/irexport_test.go) from the committed records
(testdata/expectations). The Go VM printed each expected.txt from the image beside it.

- index.json: every record, exported or refused with the reason, the totals, and for each host function and intrinsic how many exported records' code reaches it (hosts, intrinsics) and how many records' runs call it (called_hosts, called_intrinsics). exported_calling_no_host is the records whose run calls no host function; exported_not_counted the records with no called lists.
- <population>/<programs|reports>/<id>/: one record. In a directory name, "/" in the id is "__" and ":" is "_".
  - image.bin: an encoded image, format version %d, followed by its embedded files if it has any. internal/ir/encode.go, decode.go and FormatVersion define the format.
  - image-2.bin and on: the block's other test files, for a tour report with several.
  - expected.txt: the transcript, byte for byte. In an irbuild record, "<dir>" is written out as the program's directory under "<root>".
  - files/: the data files of a tour block.
  - manifest.json: what a runner needs that the image does not hold.

The irbuild population is the records whose program is a file of the repository. Those that store their program as an archive are refused. The reference population is not here: its records hold each documentation example's outcome, not what it prints.

## manifest.json

- id, population: the record in testdata/expectations/<population>.expect.
- kind: "program" runs main; "report" runs the tests and prints their report.
- format_version: ir.FormatVersion. pruned: whether the image holds only what main reaches, as nomi build ships it; why_not_pruned says why not.
- images: in the order they run. entry is the entry module's source file; program is the program's id in the tree vmhost's TestCheckExport writes, whose files a tour block of several names after the block's id; run_main says to boot and run main; label is the path a report prints before " :: " and each case's name, printed as it stands, and "" prints the bare name; tests counts the tests to run after it; modules and functions count what the image holds.
- exit: the exit status. cases: a report's count of cases (each subtests row is one), and 1 for a tour report whatever its count.
- env: variables set for the run. Set NOMI_COLOR=never, and leave NOMI_ENV unset when env does not name it.
- locales: the locales whose CLDR data the program carries, null for all of them (index.json's all_locales), whose data is root.cldr and locales.cldr in rust/nomi-locale/data. An image of a program that lists its locales carries their data. source_locale: the manifest's source locale, "" without one.
- files: null for the disk, or an in-memory file system holding files/<name> at root/<name>, with /tmp and the working directory cwd. Each image starts from a fresh one.
- display: null, or a screen that runs for ticks ticks with nothing held and then closes (stdcanvas.TourScreen).
- normalize: root is the text that stands for the repository's directory. The images and label already use it, so output needs masking only when a runner adds a path of its own.
- hosts, intrinsics: the host functions, and the crossings the Go VM answers itself, that code reachable from the run calls. The walk over-approximates.
- called_hosts, called_intrinsics: those the run that printed expected.txt called, each with how many times. The run took no fast path, so a call the VM answers in registers or in place is counted too. Both are null when the run started a task, and why_not_counted says so: another run may interleave its tasks differently.

## Producing a transcript

- program: boot when the entry declares one, run main, let the program's scope finish. The transcript is stdout, then, when stderr has anything, the line "--- stderr ---" and stderr (expectation.Transcript). vmRun in internal/vm/expectation_test.go does this.
- report: run every test, then print the report (Machine.RunTests, rt.RunTestsLabeled, rt.TestReporter), and add stderr the same way. vmReportRun in internal/vm/testreport_test.go does this.
- tour report: for each image, run main when run_main says so, then its tests, all to one stdout; then print one report over every image's tests (vmTourReportRun). Its exit is the report's.
`
