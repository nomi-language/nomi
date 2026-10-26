package stdlibadapters

import (
	"context"
	"os"
	"path/filepath"
	"testing"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/stdio"
	"github.com/nomi-language/nomi/rt"
)

// TestRtFuncs_HandlesAndSandboxes holds the stream rows over handles, the
// std/fs rows that answer a handle or read the machine's state, and the
// sandbox rows to what they do, through the generated adapters: a writer
// over a real file buffers until it closes, a reader reads it back, an
// atomic write that is given up leaves the old file, a closed handle
// answers Closed, and the same calls on a frame that reaches a sandbox
// touch the sandbox and not the disk.
func TestRtFuncs_HandlesAndSandboxes(t *testing.T) {
	table, err := Bind(&hostadapt.Env{})
	if err != nil {
		t.Fatal(err)
	}
	call := func(fr *rt.Frame, key string, args ...any) any {
		t.Helper()
		v, err := table[key](fr, args)
		if err != nil {
			t.Fatalf("%s: %v", key, err)
		}
		return v
	}
	ok := func(fr *rt.Frame, key string, args ...any) any {
		t.Helper()
		v := call(fr, key, args...)
		r, isRec := v.(*rt.Record)
		if !isRec || r.Variant().Name != "Ok" {
			t.Fatalf("%s answered %s, want an Ok", key, canonText(v, false))
		}
		return r.Field(0)
	}
	text := func(v any) string { return canonText(v, false) }

	disk := rt.NewFrame(context.Background())
	dir := t.TempDir()
	out := filepath.Join(dir, "out.txt")
	w := ok(disk, "fs_host.create", out, int64(0))
	ok(disk, "io.Writer.write_text", w, "one\n")
	ok(disk, "io.Writer.write", w, rt.Bytes("two\n"))
	if data, _ := os.ReadFile(out); len(data) != 0 {
		t.Errorf("a file writer wrote %q before a flush; it buffers", data)
	}
	ok(disk, "io.Writer.flush", w)
	ok(disk, "io.Writer.close", w)
	if got := text(call(disk, "io.Writer.close", w)); got != "results.Result/4.Err{0=io.Error/4.Closed{}}" {
		t.Errorf("a second close answered %s, want Closed", got)
	}
	if data, _ := os.ReadFile(out); string(data) != "one\ntwo\n" {
		t.Errorf("the file holds %q", data)
	}

	r := ok(disk, "fs_host.open", out)
	if got := text(ok(disk, "io.read_up_to", r, int64(2))); got != `maybe.Maybe/4.Some{0=Bytes("on")}` {
		t.Errorf("read_up_to answered %s", got)
	}
	if got := text(ok(disk, "io.Reader.read_all_text", r)); got != `String("e\ntwo\n")` {
		t.Errorf("read_all_text answered %s", got)
	}
	ok(disk, "io.Reader.close", r)
	if got := text(call(disk, "io.Reader.read_all", r)); got != "results.Result/4.Err{0=io.Error/4.Closed{}}" {
		t.Errorf("a read after close answered %s, want Closed", got)
	}

	// An atomic write that is given up leaves the old contents and nothing
	// beside them.
	w = ok(disk, "fs_host.create", out, int64(1))
	ok(disk, "io.Writer.write_text", w, "half")
	call(disk, "fs_host.discard", w)
	if data, _ := os.ReadFile(out); string(data) != "one\ntwo\n" {
		t.Errorf("a discarded atomic write left %q", data)
	}
	if entries, _ := os.ReadDir(dir); len(entries) != 1 {
		t.Errorf("a discarded atomic write left %d entries in its directory", len(entries))
	}

	held := call(disk, "io.Reader.from_text", "a\nb")
	sink := ok(disk, "fs_host.create", filepath.Join(dir, "copy.txt"), int64(0))
	if got := text(ok(disk, "io.Reader.copy_to", held, sink)); got != "Int(3)" {
		t.Errorf("copy_to answered %s", got)
	}
	ok(disk, "io.Writer.close", sink)
	if got := text(ok(disk, "io.Reader.read_all", call(disk, "io.Reader.from_bytes", rt.Bytes("xy")))); got != `Bytes("xy")` {
		t.Errorf("read_all of from_bytes answered %s", got)
	}

	if got := call(disk, "fs_host.temp_dir").(string); got != filepath.ToSlash(os.TempDir()) {
		t.Errorf("temp_dir answered %q", got)
	}
	tmp := ok(disk, "fs_host.make_temp_dir").(string)
	if info, err := os.Stat(tmp); err != nil || !info.IsDir() {
		t.Errorf("make_temp_dir answered %q, which is not a directory: %v", tmp, err)
	}
	os.RemoveAll(tmp)
	if wd, _ := os.Getwd(); ok(disk, "fs_host.current_dir").(string) != filepath.ToSlash(wd) {
		t.Errorf("current_dir is not the working directory %q", wd)
	}

	// The same rows on a frame that reaches a sandbox.
	rb := newRecordBuilder()
	files := rt.MapOf(rt.Hash, rt.Equal, []rt.MapEntry[any, any]{{Key: "in.txt", Val: rt.Bytes("seed")}})
	sandbox := call(disk, "fs_host.new_sandbox", "/work", files, rtList("empty")).(rt.FileSandbox)
	call(disk, "fs_host.sandbox_fail", sandbox, "/work/locked.txt", int64(stdio.OpCreate),
		rb.FieldVariant("io.Error", "PermissionDenied", "path", "locked.txt"), int64(0))
	boxed := rt.EnterFiles(disk, sandbox.Files())
	if got := text(ok(boxed, "fs_host.read_text", "in.txt")); got != `String("seed")` {
		t.Errorf("a sandboxed read answered %s", got)
	}
	leaked := ok(boxed, "fs_host.create", "/work/empty/new.txt", int64(0))
	ok(boxed, "io.Writer.write_text", leaked, "x")
	if got := text(call(boxed, "fs_host.create", "locked.txt", int64(0))); got != `results.Result/4.Err{0=io.Error/4.PermissionDenied{path=String("locked.txt")}}` {
		t.Errorf("an injected failure answered %s", got)
	}
	if got := ok(boxed, "fs_host.current_dir").(string); got != "/work" {
		t.Errorf("a sandbox's current_dir is %q", got)
	}
	if got := text(call(disk, "fs_host.sandbox_open", sandbox)); got != `[String("/work/empty/new.txt")]` {
		t.Errorf("sandbox_open answered %s", got)
	}
	ok(boxed, "io.Writer.close", leaked)
	if got := text(call(disk, "fs_host.sandbox_files", sandbox)); got != `{String("/work/empty/new.txt")=>Bytes("x"), String("/work/in.txt")=>Bytes("seed")}` {
		t.Errorf("sandbox_files answered %s", got)
	}
	if got := text(call(disk, "fs_host.sandbox_log", sandbox)); got != `[String("read /work/in.txt"), String("write /work/empty/new.txt"), String("write /work/locked.txt")]` {
		t.Errorf("sandbox_log answered %s", got)
	}
	if _, err := os.Stat("/work/empty/new.txt"); err == nil {
		t.Error("a sandboxed write reached the disk")
	}
}
