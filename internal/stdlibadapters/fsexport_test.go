package stdlibadapters

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"io/fs"
	"maps"
	"math"
	"math/rand"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/stdio"
	"github.com/nomi-language/nomi/rt"
)

// The scripts of each file system, and about how many operations one has.
const (
	fsScripts    = 60
	fsScriptSize = 60
)

// TestFsExport writes scripts of operations on a file system with what each
// answered, for the Rust engine's to answer the same
// (rust/nomi-host/tests/cases.rs). It runs only when NOMI_FS_EXPORT names the
// file to write, an absolute path. A third of the scripts run on the disk,
// each in a directory of its own, a third on a sandbox, and a third on a
// directory of the disk that `fs.within` confines them to, with paths and
// links that lead out of it.
//
// A script starts with a line that says which: {"script":"disk"}. Its other
// lines are those of TestHostExport, a call of a host function and its
// answer, with these differences:
//
//   - An answer that is a handle, or a name made up at random, is kept, and
//     written @ and its number in the script, from 0. An argument is written
//     the same way.
//   - The directory of a disk's script is /ROOT, and that of its temporary
//     files /TMP.
//   - What the machine or the clock decides in metadata's answer is written ~
//     (steadyMetadata).
//
// Each script ends with everything in the file system, and a sandbox's with
// its log and its open handles too. The operations come from a fixed seed.
func TestFsExport(t *testing.T) {
	path := os.Getenv("NOMI_FS_EXPORT")
	if path == "" {
		t.Skip("writes scripts of file operations for the Rust engine; set NOMI_FS_EXPORT to the file to write")
	}
	table, err := Bind(&hostadapt.Env{})
	if err != nil {
		t.Fatal(err)
	}
	file, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	out := bufio.NewWriter(file)
	x := &hostExport{t: t, table: table, rnd: rand.New(rand.NewSource(20261227)), enc: json.NewEncoder(out), ctx: context.Background()}
	x.enc.SetEscapeHTML(false)
	rb = newRecordBuilder()
	base, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}

	counts, kinds := map[string]int{}, map[string]int{}
	for n := range 3 * fsScripts {
		s := &fsScript{hostExport: x, disk: n/fsScripts != 1, confined: n/fsScripts == 2, counts: counts, kinds: kinds}
		s.run(filepath.Join(base, fmt.Sprint(n)), n%fsScripts)
	}
	if err := out.Flush(); err != nil {
		t.Fatal(err)
	}
	total := 0
	for _, name := range slices.Sorted(maps.Keys(counts)) {
		t.Logf("%s: %d", name, counts[name])
		total += counts[name]
	}
	t.Logf("errors: %v", kinds)
	for name := range table {
		if (strings.HasPrefix(name, "fs/host.") || strings.HasPrefix(name, "io.File.")) && counts[name] == 0 && fsLeftOut[name] == "" {
			t.Errorf("no script calls %s", name)
		}
	}
	t.Logf("%d operations; check them with NOMI_FS_CASES=%s cargo test --manifest-path rust/Cargo.toml -p nomi-host", total, path)
}

// fsLeftOut is the functions of a file system that no script calls, with the
// reason.
var fsLeftOut = map[string]string{
	"fs/host.disk_usage": "it answers what the machine's disk has",
}

// fsScript is one script: a file system and the handles its operations
// answered.
type fsScript struct {
	*hostExport
	disk bool
	// confined is whether the operations act through files, which is what is
	// under the directory site of root. Otherwise files is the first kept.
	confined bool
	files    fsKept
	root     string
	kept     []any
	counts   map[string]int
	// kinds is how often each kind of io.Error was answered.
	kinds map[string]int
}

// fsKept is an argument that an operation before answered.
type fsKept int

// fsNames are the parts of a path. A disk's paths stay in its directory: one
// has a single "..", which is not first, and no link leads to the directory
// or out of it.
var fsNames = []string{"a", "a", "b", "b.txt", "d", "d", "d", "e", "l", "l", "é", "missing"}

func (s *fsScript) path() any {
	if s.confined && s.rnd.Intn(3) != 0 {
		return s.confinedPath()
	}
	if s.rnd.Intn(3) == 0 {
		return []any{"a", "b", "d/a", "d/b", "d"}[s.rnd.Intn(5)]
	}
	switch s.rnd.Intn(60) {
	case 0:
		return ""
	case 1:
		return "."
	case 2:
		return "a\x00b"
	case 3:
		return strings.Repeat("n", 300)
	case 4:
		if !s.disk {
			return "/"
		}
	case 5:
		if !s.disk {
			return "../../x"
		}
	}
	var parts []string
	for range 1 + s.rnd.Intn(3) {
		parts = append(parts, fsNames[s.rnd.Intn(len(fsNames))])
	}
	switch up := s.rnd.Intn(12) == 0; {
	case up && !s.disk:
		// Go's sandbox makes a file past a ".." that no directory is before
		// (rust/go-defects.md).
		parts = append([]string{"..", "work"}, parts...)
	case up:
		parts = append(parts, "..")
		if s.rnd.Intn(2) == 0 {
			parts = append(parts, fsNames[s.rnd.Intn(len(fsNames))])
		}
	}
	p := strings.Join(parts, "/")
	switch s.rnd.Intn(16) {
	case 0:
		p += "/"
	case 1:
		p = "./" + strings.ReplaceAll(p, "/", "//")
	case 2, 3:
		p = s.root + "/" + p
	}
	return p
}

// confinedPath is a path from the directory site, which may lead out of it.
// None reaches past the script's own directory, were it to be followed.
func (s *fsScript) confinedPath() string {
	names := []string{"up", "file", "home", "in", "d", "d", "a", "l", "missing"}
	var parts []string
	for range 1 + s.rnd.Intn(3) {
		parts = append(parts, names[s.rnd.Intn(len(names))])
	}
	if s.rnd.Intn(3) == 0 {
		parts = slices.Insert(parts, s.rnd.Intn(len(parts)+1), "..")
	}
	p := strings.Join(parts, "/")
	switch s.rnd.Intn(8) {
	case 0:
		p += "/"
	case 1:
		p = s.root + "/site/" + p
	case 2:
		p = s.root + "/" + []string{"secret", "site", "sites", "out/secret", "site/../secret"}[s.rnd.Intn(5)]
	case 3:
		p = []string{"..", "../secret", "../site/a", "./../out", "d/../../secret"}[s.rnd.Intn(5)]
	}
	return p
}

// target is what a link leads to.
func (s *fsScript) target() any {
	if s.confined && s.rnd.Intn(2) == 0 {
		return []any{"..", "../secret", "../out", "d/../../out", "up", "file", "in", "d/", "a/", ".", "back", s.root + "/site/a", s.root + "/secret"}[s.rnd.Intn(13)]
	}
	if s.rnd.Intn(5) == 0 {
		return s.root + "/d"
	}
	return []any{"a", "b", "d", "d/a", "l", "missing", "e", "", "a\x00"}[s.rnd.Intn(9)]
}

func (s *fsScript) data() any {
	blobs := []rt.Bytes{"", "x", "hello\nworld\n", "one\r\ntwo\n\nthree", "\xff\xfe", "ok \xc3", "é漢"}
	if s.rnd.Intn(20) == 0 {
		return rt.Bytes(strings.Repeat("0123456789abcde\n", 5000))
	}
	return blobs[s.rnd.Intn(len(blobs))]
}

// fsSome is one of the last values kept of T's type, or false. The whole disk
// is none of them for a script that is confined.
func fsSome[T any](s *fsScript) (any, bool) {
	var slots []any
	for n, v := range s.kept {
		if _, ok := v.(T); ok && fsKept(n) >= s.files {
			slots = append(slots, fsKept(n))
		}
	}
	if len(slots) == 0 {
		return nil, false
	}
	return s.pick(slots[max(0, len(slots)-3):]), true
}

// call writes a call and its answer. A path a call answers at random is kept.
func (s *fsScript) call(name string, args ...any) any {
	s.t.Helper()
	line := hostLine{Name: name, Args: []string{}}
	given := make([]any, len(args))
	for n, a := range args {
		if slot, ok := a.(fsKept); ok {
			line.Args = append(line.Args, fmt.Sprintf("@%d", slot))
			given[n] = s.kept[slot]
			continue
		}
		line.Args = append(line.Args, s.steady(s.textOf(a)))
		given[n] = a
	}
	got := classify(func() (rt.Value, error) { return s.table[name](rt.NewFrame(s.ctx), given) })
	switch {
	case got.err != nil || got.panic != "":
		s.t.Fatalf("%s(%s): %v %s", name, strings.Join(line.Args, ", "), got.err, got.panic)
	case got.fault != "":
		line.Fault = got.fault
	default:
		line.Want = s.answer(name, got.val)
	}
	if err := s.enc.Encode(line); err != nil {
		s.t.Fatal(err)
	}
	s.counts[name]++
	return got.val
}

func (s *fsScript) answer(name string, v any) string {
	held := v
	if r, ok := v.(*rt.Record); ok && r.Desc.Short == "Result" {
		held = r.Field(0)
		if r.Variant().Name == "Err" {
			s.kinds[held.(*rt.Record).Variant().Name]++
			held = nil
		}
	}
	keep := strings.HasPrefix(name, "fs/host.make_temp") && held != nil
	switch held.(type) {
	case rt.Reader, rt.Writer, rt.File, rt.FileSystem:
		keep = true
	}
	if keep {
		s.kept = append(s.kept, held)
		return fmt.Sprintf("@%d", len(s.kept)-1)
	}
	text := s.steady(s.textOf(v))
	if strings.HasSuffix(name, "metadata") {
		return steadyMetadata(text)
	}
	return text
}

// steady is a value's text with the names the script's directories have in
// every run.
func (s *fsScript) steady(text string) string {
	if s.disk {
		text = strings.ReplaceAll(text, fmt.Sprintf("%x", s.root), fmt.Sprintf("%x", "/ROOT"))
	}
	return strings.ReplaceAll(text, fmt.Sprintf("%x", os.TempDir()), fmt.Sprintf("%x", "/TMP"))
}

// steadyMetadata is metadata's answer with ~ for what differs from run to
// run: a time that is not one a script sets, the length of a link to the
// script's directory, the device, the inode and the owner. That each is there
// stays.
func steadyMetadata(text string) string {
	inner, ok := strings.CutPrefix(text, "rresults.Result#Ok([")
	if !ok {
		return text
	}
	fields := strings.Split(inner, ",")
	for n, field := range fields {
		var value int64
		if _, err := fmt.Sscanf(field, "roption.Option#Some(i%d)", &value); err != nil {
			continue
		}
		now := n == 2 || n >= 4 && n <= 6
		long := n == 1 && fields[0] == "roption.Option#Some(i2)" && value > 20
		if now && value > 1_750_000_000_000_000_000 || long || n >= 8 {
			end := field[strings.Index(field, ")")+1:]
			fields[n] = "roption.Option#Some(~)" + end
		}
	}
	return "rresults.Result#Ok([" + strings.Join(fields, ",")
}

func fsOption(v any) any {
	if v == nil {
		return rb.Variant("option.Option", "None")
	}
	return rb.Variant("option.Option", "Some", v)
}

// fsErrors are the errors a sandbox is told to fail with, each kind that
// io.Error has, with their fields as std declares them.
func fsErrors() []any {
	var errors []any
	add := func(name string, kv ...any) {
		spec := rt.VariantSpec{Name: name}
		var vals []any
		for n := 0; n < len(kv); n += 2 {
			spec.Shape = rt.VariantFields
			spec.Fields = append(spec.Fields, rt.FieldSpec{Name: kv[n].(string), Type: rt.SlotTypeOf(kv[n+1])})
			vals = append(vals, kv[n+1])
		}
		errors = append(errors, rb.variant("io.Error", spec, vals))
	}
	for _, name := range []string{"NotFound", "AlreadyExists", "PermissionDenied", "NotADirectory", "IsADirectory", "DirectoryNotEmpty", "Truncated", "NoSpace", "ReadOnly", "Reset"} {
		add(name, "path", "told")
	}
	for _, name := range []string{"TooManyOpen", "Closed", "BrokenPipe", "TimedOut"} {
		add(name)
	}
	add("InvalidPath", "path", "told", "reason", "why")
	add("InvalidText", "path", "told", "offset", int64(3))
	add("Corrupt", "path", "told", "reason", "why")
	add("Unsupported", "operation", "op", "target", "told")
	add("Other", "operation", "op", "path", "told", "code", "EIO")
	return errors
}

func (s *fsScript) run(dir string, number int) {
	kind := "sandbox"
	files := fsKept(0)
	s.root = "/work"
	if s.disk {
		kind, s.root = "disk", dir+"/in/root"
		for _, d := range []string{s.root, dir + "/tmp"} {
			if err := os.MkdirAll(d, 0o755); err != nil {
				s.t.Fatal(err)
			}
		}
		s.t.Chdir(s.root)
		s.t.Setenv("TMPDIR", dir+"/tmp")
		// So that t.TempDir can be removed.
		defer filepath.WalkDir(dir, func(p string, e fs.DirEntry, _ error) error {
			if e != nil && e.IsDir() {
				return os.Chmod(p, 0o755)
			}
			return nil
		})
	}
	if err := s.enc.Encode(map[string]string{"script": kind}); err != nil {
		s.t.Fatal(err)
	}
	if s.disk {
		s.call("fs/host.here")
		s.call("fs/host.create_dir", files, "d", false)
		s.call("fs/host.write", files, "a", rt.Bytes("first\nsecond"), int64(0))
	} else {
		pairs := func(kv ...any) any {
			var entries []rt.MapEntry[any, any]
			for n := 0; n < len(kv); n += 2 {
				entries = append(entries, rt.MapEntry[any, any]{Key: kv[n], Val: kv[n+1]})
			}
			return rt.MapOf(rt.Hash, rt.Equal, entries)
		}
		s.call("fs/host.new_sandbox", s.root, pairs("a", rt.Bytes("first\nsecond"), "/work/d/b", rt.Bytes("b")), rtList("e"), pairs("l", "d"))
		for range s.rnd.Intn(7) {
			op, name := int64(1+s.rnd.Intn(int(stdio.OpSync))), "/work/"+[]string{"a", "b", "d", "d/a", "d/b"}[s.rnd.Intn(5)]
			s.call("fs/host.sandbox_fail", files, name, op, s.pick(fsErrors()), int64(s.rnd.Intn(3)))
		}
	}
	if s.confined {
		s.confine(files)
	}
	for range fsScriptSize/2 + s.rnd.Intn(fsScriptSize) {
		if s.confined && s.rnd.Intn(10) == 0 {
			// Something outside of the confined program puts a link in the
			// place of a name.
			name := []string{"site/d", "site/l", "site/a"}[s.rnd.Intn(3)]
			s.call("fs/host.remove_all", files, name)
			s.call("fs/host.create_symlink", files, name, []any{"../out", "../secret", "in", "back"}[s.rnd.Intn(4)])
		}
		var on any = s.files
		if some, ok := fsSome[rt.FileSystem](s); ok && s.rnd.Intn(4) == 0 {
			on = some
		}
		s.step(on)
	}
	if !s.disk {
		s.call("fs/host.sandbox_open", files)
		s.call("fs/host.sandbox_log", files)
	}
	s.temps(s.files)
	s.locks(s.files)
	s.grown(s.files)
	if number == 0 {
		s.faults(s.files)
	}
	s.end(files)
}

// confine makes the directory site, with links that lead out of it and links
// that do not, and has the script act on what is under it.
func (s *fsScript) confine(whole any) {
	s.call("fs/host.create_dir", whole, "site/d", true)
	s.call("fs/host.create_dir", whole, "site/back", true)
	s.call("fs/host.create_dir", whole, "out", false)
	for _, name := range []string{"secret", "out/secret", "site/a", "site/d/a"} {
		s.call("fs/host.write", whole, name, rt.Bytes(name), int64(0))
	}
	links := [][2]string{{"up", ".."}, {"file", "../secret"}, {"home", s.root + "/site/a"}, {"in", "d/../a"}, {"d/l", "../l"}}
	for _, link := range links {
		s.call("fs/host.create_symlink", whole, "site/"+link[0], link[1])
	}
	s.call("fs/host.within", whole, "site")
	s.files = fsKept(len(s.kept) - 1)
	s.call("fs/host.current_dir", s.files)
	s.call("fs/host.owner_name", s.files, int64(0), false)
}

// step is one operation, or a few that belong together.
func (s *fsScript) step(files any) {
	mode := func() any { return int64(s.rnd.Intn(4)) }
	moment := func() any {
		return fsOption([]any{nil, int64(0), int64(-1), int64(1_600_000_000_000_000_000), int64(1_234_567_891_234_567_891), int64(-5_000_000_001)}[s.rnd.Intn(6)])
	}
	most := func() any { return []any{int64(1), int64(3), int64(100), int64(100_000)}[s.rnd.Intn(4)] }
	place := func() any {
		return []any{int64(0), int64(1), int64(5), int64(12), int64(100), hBig("18446744073709551616")}[s.rnd.Intn(6)]
	}
	switch s.rnd.Intn(36) {
	case 0, 1:
		s.call("fs/host.read", files, s.path())
	case 2, 3:
		s.call("fs/host.read_text", files, s.path())
	case 4, 5, 6:
		s.call("fs/host.write", files, s.path(), s.data(), mode())
	case 7, 33, 34:
		s.call("fs/host.open", files, s.path())
	case 8, 9:
		m := mode()
		before := len(s.kept)
		s.call("fs/host.create", files, s.path(), m)
		if len(s.kept) > before && (m == int64(1) || s.rnd.Intn(2) == 0) {
			// An atomic write has a file with a name of its own beside the
			// other until it ends.
			w := fsKept(before)
			s.call("io.Writer.write", w, s.data())
			s.call([]string{"io.Writer.close", "io.Writer.close", "io.Writer.discard"}[s.rnd.Intn(3)], w)
		}
	case 10, 11:
		s.call("fs/host.list", files, s.path())
	case 12, 13:
		s.call("fs/host.create_dir", files, s.path(), s.rnd.Intn(2) == 0)
	case 14:
		s.call("fs/host.remove", files, s.path())
	case 15:
		if s.rnd.Intn(3) == 0 {
			s.call("fs/host.remove_all", files, s.path())
		}
	case 16:
		s.call("fs/host.sync_dir", files, s.path())
	case 17, 18:
		// Go's sandbox loses its root (rust/go-defects.md).
		if from := s.path(); from != "/" {
			s.call("fs/host.rename", files, from, s.path())
		}
	case 19:
		s.call("fs/host.copy", files, s.path(), s.path())
	case 20:
		s.call("fs/host.metadata", files, s.path())
	case 21:
		s.call("fs/host.link_metadata", files, s.path())
	case 22, 23:
		s.call("fs/host.create_symlink", files, s.path(), s.target())
	case 24:
		s.call("fs/host.create_link", files, s.path(), s.path())
	case 25:
		s.call("fs/host.read_link", files, s.path())
	case 26:
		modes := []any{int64(0), int64(0o400), int64(0o444), int64(0o555), int64(0o600), int64(0o644), int64(0o700), int64(0o755), int64(0o777), int64(0o1777), int64(0o4755), int64(-1), int64(1 << 20), hBig("18446744073709551616")}
		s.call("fs/host.set_mode", files, s.path(), s.pick(modes))
	case 27:
		p := s.path()
		s.call("fs/host.set_times", files, p, moment(), moment())
		s.call("fs/host.metadata", files, p)
	case 28:
		s.call("fs/host.touch", files, s.path())
	case 29:
		owners := []any{int64(-1), hBig("18446744073709551616"), int64(1 << 40)}
		if !s.disk {
			owners = append(owners, int64(0), int64(501))
		}
		s.call("fs/host.set_owner", files, s.path(), s.pick(owners), s.pick(owners), s.rnd.Intn(2) == 0)
		s.call("fs/host.owner_name", files, s.pick([]any{int64(-1), int64(0), int64(4_000_000), hBig("18446744073709551616")}), s.rnd.Intn(2) == 0)
	case 30:
		s.call("fs/host.current_dir", files)
		s.call("fs/host.temp_dir", files)
	case 31, 35:
		s.call("fs/host.open_file", files, s.path(), int64(s.rnd.Intn(3)))
	case 32:
		if s.disk && !s.confined {
			break
		}
		if some, ok := fsSome[rt.FileSystem](s); ok && some != s.files && s.rnd.Intn(2) == 0 {
			s.call("fs/host.release", some)
		} else {
			s.call("fs/host.within", files, s.path())
		}
	}
	for range 4 {
		s.onHandle(most, place)
	}
}

// onHandle is an operation on an open handle, or on one that was closed.
func (s *fsScript) onHandle(most, place func() any) {
	r, reads := fsSome[rt.Reader](s)
	w, writes := fsSome[rt.Writer](s)
	f, isFile := fsSome[rt.File](s)
	switch s.rnd.Intn(5) {
	case 0, 4:
		if !reads {
			return
		}
		switch s.rnd.Intn(8) {
		case 0:
			s.call("io.Reader.read_all", r)
		case 1:
			s.call("io.Reader.read_all_text", r)
		case 2, 3:
			s.call("io.Reader.read_line", r)
		case 4, 5:
			s.call("io.read_up_to", r, most())
		case 6:
			if writes {
				s.call("io.Reader.copy_to", r, w)
			}
		case 7:
			s.call("io.Reader.close", r)
		}
	case 1:
		if !writes {
			return
		}
		switch s.rnd.Intn(6) {
		case 0, 1:
			s.call("io.Writer.write", w, s.data())
		case 2:
			s.call("io.Writer.write_text", w, "text\n")
		case 3:
			s.call("io.Writer.flush", w)
		case 4:
			s.call("io.Writer.close", w)
		case 5:
			s.call("io.Writer.discard", w)
		}
	case 2, 3:
		if !isFile {
			return
		}
		switch s.rnd.Intn(14) {
		case 0, 1:
			s.call("io.file_read", f, most())
		case 2:
			s.call("io.File.read_at", f, place(), most())
		case 3, 4:
			s.call("io.File.write", f, s.data())
		case 5:
			s.call("io.File.write_at", f, []any{int64(0), int64(3), int64(20)}[s.rnd.Intn(3)], s.data())
		case 6:
			s.call("io.File.seek", f, place())
		case 7:
			s.call("io.File.position", f)
		case 8:
			s.call("io.File.size", f)
		case 9:
			s.call("io.File.truncate", f, []any{int64(0), int64(2), int64(30)}[s.rnd.Intn(3)])
		case 10:
			s.call([]string{"io.File.sync", "io.File.sync_data"}[s.rnd.Intn(2)], f)
		case 11:
			s.call("io.File.close", f)
		default:
			s.lock(f, place)
		}
	}
}

// lock makes a handle's lock on some bytes another, or none, and may wait for
// it.
func (s *fsScript) lock(f any, place func() any) {
	s.call("fs/host.lock", f, int64(s.rnd.Intn(3)), place(), place(), hDur(int64(s.rnd.Intn(2)*1_000_000)))
}

// locks is locks on one file by several handles, which are closed one by one.
func (s *fsScript) locks(files any) {
	s.call("fs/host.write", files, "locks", rt.Bytes("some bytes"), int64(0))
	var handles []any
	for _, access := range []int64{1, 1, 1, 0} {
		opened := fsKept(len(s.kept))
		s.call("fs/host.open_file", files, "locks", access)
		if len(s.kept) > int(opened) {
			handles = append(handles, opened)
		}
	}
	place := func() any { return []any{int64(0), int64(1), int64(2), int64(5), int64(1 << 40)}[s.rnd.Intn(5)] }
	for len(handles) > 0 {
		for range 5 * len(handles) {
			s.lock(s.pick(handles), place)
		}
		last := len(handles) - 1
		s.call("io.File.close", handles[last])
		handles = handles[:last]
	}
	s.call("fs/host.remove", files, "locks")
}

// grown is reads of a file that others add to once the reader has met its end.
// A disk's file has more to read then. A sandbox's reader has what the file
// held when it was opened.
func (s *fsScript) grown(files any) {
	add := func(text string) { s.call("fs/host.write", files, "grown", rt.Bytes(text), int64(2)) }
	add("first\nsecond\nthird")
	r := fsKept(len(s.kept))
	s.call("fs/host.open", files, "grown")
	copied := fsKept(len(s.kept))
	s.call("fs/host.create", files, "copied", int64(0))
	if len(s.kept) != int(copied)+1 {
		s.t.Fatal("a script did not open the file that grows and the one it is copied to")
	}
	s.call("io.Reader.read_all", r)
	s.call("io.Reader.read_line", r)
	add("more\npart")
	s.call("io.Reader.read_all_text", r)
	// The end of a line that has no line feed yet is the end of the line.
	add("one\ntw")
	for _, text := range []string{"o\n", "", ""} {
		s.call("io.Reader.read_line", r)
		s.call("io.Reader.read_line", r)
		add(text)
	}
	add("a few")
	for range 3 {
		s.call("io.read_up_to", r, int64(3))
	}
	add("copied")
	s.call("io.Reader.copy_to", r, copied)
	s.call("io.Reader.copy_to", r, copied)
	s.call("io.Reader.close", r)
	s.call("io.Writer.close", copied)
	s.call("fs/host.read", files, "copied")
	s.call("fs/host.remove", files, "copied")
	s.call("fs/host.remove", files, "grown")
}

// temps makes the files with names of their own, uses them and removes them.
func (s *fsScript) temps(files any) {
	if s.disk {
		// In a directory that takes no file the error has the name made up.
		dir := s.root
		if s.confined {
			dir += "/site"
		}
		s.call("fs/host.set_mode", fsKept(0), dir, int64(0o755))
	}
	for _, directory := range []bool{true, false} {
		made := fsKept(len(s.kept))
		s.call("fs/host.make_temp", files, directory)
		if len(s.kept) == int(made) {
			continue
		}
		s.call("fs/host.metadata", files, made)
		s.call("fs/host.remove_all", files, made)
	}
	made := fsKept(len(s.kept))
	s.call("fs/host.make_temp_dir", files)
	if len(s.kept) > int(made) {
		s.call("fs/host.list", files, made)
		s.call("fs/host.metadata", files, made)
		s.call("fs/host.remove", files, made)
	}
}

// faults is the calls that stop the program, once for each file system.
func (s *fsScript) faults(files any) {
	s.call("io.Reader.from_text", "abc")
	s.call("io.read_up_to", fsKept(len(s.kept)-1), int64(0))
	s.call("fs/host.write", files, "far", rt.Bytes("x"), int64(0))
	s.call("fs/host.open_file", files, "far", int64(1))
	far := fsKept(len(s.kept) - 1)
	s.call("io.File.seek", far, int64(math.MaxInt64))
	s.call("io.file_read", far, int64(1))
	if s.disk {
		// Go's sandbox panics (rust/go-defects.md).
		s.call("io.File.write", far, rt.Bytes("xy"))
	}
	s.call("io.File.write_at", far, hBig("18446744073709551616"), rt.Bytes("xy"))
	s.call("io.File.truncate", far, hBig("18446744073709551616"))
	s.call("io.File.close", far)
	s.call("fs/host.set_times", files, "far", fsOption(hBig("18446744073709551616")), fsOption(nil))
	s.call("fs/host.metadata", files, "far")
}

// end closes what is open and writes all that the file system holds.
func (s *fsScript) end(files any) {
	for n, v := range s.kept {
		switch v.(type) {
		case rt.Reader:
			s.call("io.Reader.close", fsKept(n))
		case rt.Writer:
			s.call("io.Writer.close", fsKept(n))
		case rt.File:
			s.call("io.File.close", fsKept(n))
		}
	}
	if !s.disk {
		s.call("fs/host.sandbox_files", files)
	}
	dirs := []string{"."}
	for len(dirs) > 0 {
		dir := dirs[0]
		dirs = dirs[1:]
		r := s.call("fs/host.list", files, dir).(*rt.Record)
		entries, _ := r.Field(0).(*rt.List[any])
		for ; entries != nil; entries = entries.Tail {
			entry := entries.Head.(string)
			p := dir + "/" + entry[1:]
			s.call("fs/host.link_metadata", files, p)
			switch entry[0] {
			case 'd':
				dirs = append(dirs, p)
			case 'l':
				s.call("fs/host.read_link", files, p)
			case 'f':
				s.call("fs/host.read", files, p)
			}
		}
	}
}
