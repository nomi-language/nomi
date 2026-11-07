package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// The release rules (spec §9 *Releasing resources*): a resource a body
// acquires is released by a deferred call or handed on, and a Commit value
// whose discard is deferred is committed on every normal return.

const releaseImports = "import std::fs\nimport std::io.{self, Error, Reader, Writer}\n\n"

// releaseErrors checks src with std and returns the release rules' errors.
func releaseErrors(t *testing.T, src string) []analysis.TypeError {
	t.Helper()
	var out []analysis.TypeError
	for _, e := range checkWithStdlib(releaseImports + src) {
		if e.Code == analysis.UnreleasedResourceCode || e.Code == analysis.UncommittedResourceCode {
			out = append(out, e)
		} else if !strings.Contains(e.Message, "never read") {
			t.Fatalf("the front end rejects this for another reason: %s", e.Error())
		}
	}
	return out
}

// releaseLine is line n of src as releaseErrors numbers it.
func releaseLine(n int) int { return n + strings.Count(releaseImports, "\n") }

func expectReleaseErrors(t *testing.T, src string, want ...string) []analysis.TypeError {
	t.Helper()
	errs := releaseErrors(t, src)
	var got []string
	for _, e := range errs {
		got = append(got, e.Error())
	}
	if len(got) != len(want) {
		t.Fatalf("got %d errors, want %d:\n  %s", len(got), len(want), strings.Join(got, "\n  "))
	}
	for i := range want {
		if got[i] != want[i] {
			t.Errorf("error %d:\n got  %s\n want %s", i, got[i], want[i])
		}
	}
	return errs
}

func at(line, col int, msg string) string {
	return analysis.TypeError{Line: releaseLine(line), Col: col, Message: msg}.Error()
}

func TestReleaseDeferredIsAccepted(t *testing.T) {
	expectReleaseErrors(t, `fn first(path: String) -> Result<Maybe<String>, Error> {
    r = fs.open(path)?
    defer Reader.close_quietly(r)
    Reader.read_line(r)
}
`)
}

func TestReleaseMissingDeferIsAnError(t *testing.T) {
	expectReleaseErrors(t, `fn all(path: String) -> Result<String, Error> {
    r = fs.open(path)?
    Reader.read_all_text(r)
}
`, at(2, 5, "`r` is never released; write `defer Reader.close_quietly(r)` after it, or return it"))
}

func TestReleaseHandedOnIsAccepted(t *testing.T) {
	expectReleaseErrors(t, `struct Pair {
    reader: Reader
    name: String
}

fn returned(path: String) -> Result<Reader, Error> {
    r = fs.open(path)?
    Ok(r)
}

fn returned_early(path: String, early: Bool) -> Result<Reader, Error> {
    r = fs.open(path)?
    if early { return Ok(r) }
    Ok(r)
}

fn in_a_tuple(path: String) -> Result<#(Reader, String), Error> {
    r = fs.open(path)?
    Ok(#(r, path))
}

fn stored(path: String) -> Result<Pair, Error> {
    r = fs.open(path)?
    pair = Pair{reader: r, name: path}
    Ok(pair)
}

fn from_a_case(path: String) -> Result<Reader, Error> {
    r = case fs.open(path) {
        Ok(r) -> r
        Err(e) -> return Err(e)
    }
    Ok(r)
}
`)
}

func TestReleasePassingToACallIsAUse(t *testing.T) {
	expectReleaseErrors(t, `fn consume(r: Reader) -> Result<String, Error> {
    defer Reader.close_quietly(r)
    Reader.read_all_text(r)
}

fn caller(path: String) -> Result<String, Error> {
    r = fs.open(path)?
    consume(r)
}
`, at(7, 5, "`r` is never released; write `defer Reader.close_quietly(r)` after it, or return it"))
}

func TestReleaseDoesNotApplyToStandardStreamsOrMemory(t *testing.T) {
	expectReleaseErrors(t, `fn greet() {
    w = io.stdout
    _ = Writer.print(w, "hi")
    r = Reader.from_text("a\nb\n")
    _ = Reader.read_line(r)
}
`)
}

func TestReleaseOnlyTheBindingsBlockDefers(t *testing.T) {
	expectReleaseErrors(t, `fn half(path: String, close: Bool) -> Result<String, Error> {
    r = fs.open(path)?
    if close {
        defer Reader.close_quietly(r)
    }
    Reader.read_all_text(r)
}
`, at(2, 5, "`r` is never released; write `defer Reader.close_quietly(r)` after it, or return it"))
}

func TestReleaseCaseArmBindsAnAcquisition(t *testing.T) {
	expectReleaseErrors(t, `fn arm(path: String) -> Result<String, Error> {
    case fs.open(path) {
        Ok(r) -> Reader.read_all_text(r)
        Err(e) -> Err(e)
    }
}

fn arm_block(path: String) -> Result<String, Error> {
    case fs.open(path) {
        Ok(r) -> {
            defer Reader.close_quietly(r)
            Reader.read_all_text(r)
        }
        Err(e) -> Err(e)
    }
}
`, at(3, 12, "`r` is never released; write `defer Reader.close_quietly(r)` after it, or return it"))
}

func TestReleaseUserType(t *testing.T) {
	expectReleaseErrors(t, `struct Lock {
    name: String
}

impl Release for Lock {
    fn release(lock: Lock) {
        unlock(lock)
    }
}

fn unlock(lock: Lock) {
    _ = lock
}

fn take(name: String) -> Result<Lock, String> {
    Ok(Lock{name})
}

fn held() -> Result<Unit, String> {
    lock = take("a")?
    defer unlock(lock)
    Ok(Unit)
}

fn forgotten() -> Result<Unit, String> {
    lock = take("a")?
    _ = lock.name
    Ok(Unit)
}
`, at(26, 5, "`lock` is never released; write `defer unlock(lock)` after it, or return it"))
}

func TestReleaseAViewOfAResourceIsNotAnAcquisition(t *testing.T) {
	expectReleaseErrors(t, `import std::sql.{self, Conn}

fn work(conn: Conn) -> Result<Unit, sql.Error> {
    tx = Conn.begin(conn)?
    Conn.commit(tx)
}
`)
}

func TestCommitOnTheSuccessPathIsAccepted(t *testing.T) {
	expectReleaseErrors(t, `fn save(path: String, rows: List<String>) -> Result<Unit, Error> {
    w = fs.create(path, mode: .ReplaceAtomically)?
    defer Writer.discard(w)
    Writer.write_lines(w, rows)?
    Writer.close(w)?
    Ok(Unit)
}

fn save_tail(path: String) -> Result<Unit, Error> {
    w = fs.create(path)?
    defer Writer.discard(w)
    Writer.write_text(w, "x")?
    Writer.close(w)
}
`)
}

func TestCommitIsNotNeededOnAFailurePath(t *testing.T) {
	expectReleaseErrors(t, `fn save(path: String, fail: Bool) -> Result<Unit, Error> {
    w = fs.create(path)?
    defer Writer.discard(w)
    Writer.write_text(w, "x")?
    if fail { return Err(Error.TimedOut) }
    _ = Writer.write_text(w, "y")!
    if fail { unreachable "stopped" }
    Writer.close(w)?
    Ok(Unit)
}
`)
}

func TestCommitMissingOnOkIsAnError(t *testing.T) {
	expectReleaseErrors(t, `fn save(path: String) -> Result<Unit, Error> {
    w = fs.create(path)?
    defer Writer.discard(w)
    Writer.write_text(w, "x")?
    Ok(Unit)
}
`, at(5, 5, "`w` is discarded here: this path returns without `Writer.close(w)?`"))
}

func TestCommitMissingAtTheEndOfAUnitFunctionIsAnError(t *testing.T) {
	expectReleaseErrors(t, `fn save(path: String) {
    w = fs.create(path)!
    defer Writer.discard(w)
    Writer.write_text(w, "x")!
}
`, at(4, 5, "`w` is discarded here: this path returns without `Writer.close(w)!`"))
}

func TestCommitOnEveryBranchIsAccepted(t *testing.T) {
	expectReleaseErrors(t, `fn save(path: String, header: Bool) -> Result<Unit, Error> {
    w = fs.create(path)?
    defer Writer.discard(w)
    if header {
        Writer.write_text(w, "h")?
        Writer.close(w)?
        Ok(Unit)
    } else {
        Writer.close(w)?
        Ok(Unit)
    }
}
`)
}

func TestCommitMissingOnOneBranchIsAnErrorThere(t *testing.T) {
	expectReleaseErrors(t, `fn save(path: String, header: Bool) -> Result<Unit, Error> {
    w = fs.create(path)?
    defer Writer.discard(w)
    if header {
        Writer.write_text(w, "h")?
        return Ok(Unit)
    }
    Writer.close(w)?
    Ok(Unit)
}
`, at(6, 9, "`w` is discarded here: this path returns without `Writer.close(w)?`"))
}

func TestCommitNotNeededAfterACommittingRelease(t *testing.T) {
	expectReleaseErrors(t, `fn log(path: String) -> Result<Unit, Error> {
    w = fs.create(path, mode: .Append)?
    defer Writer.close_quietly(w)
    Writer.write_text(w, "x")?
    Ok(Unit)
}
`)
}

func TestCommitDiscardingOnPurposeSettles(t *testing.T) {
	expectReleaseErrors(t, `fn abandon(path: String) -> Result<Unit, Error> {
    w = fs.create(path, mode: .ReplaceAtomically)?
    defer Writer.discard(w)
    Writer.write_text(w, "half")?
    Writer.discard(w)
    Ok(Unit)
}
`)
}

func TestReleaseInATestBodyAndALambda(t *testing.T) {
	expectReleaseErrors(t, `fn each(paths: List<String>) {
    Iter.each(paths, fn p -> {
        r = fs.open(p)!
        _ = Reader.read_line(r)
    })
}

test "reads" {
    r = fs.open("a")?
    assert Reader.read_line(r) == Ok(None)
}
`,
		at(3, 9, "`r` is never released; write `defer Reader.close_quietly(r)` after it, or return it"),
		at(9, 5, "`r` is never released; write `defer Reader.close_quietly(r)` after it, or return it"))
}

func TestReleaseFixDefersAndCommits(t *testing.T) {
	errs := expectReleaseErrors(t, `fn save(path: String) -> Result<Unit, Error> {
    w = fs.create(path)?
    Writer.write_text(w, "x")?
    Ok(Unit)
}
`, at(2, 5, "`w` is never released; write `defer Writer.discard(w)` after it, or return it"))
	fix := errs[0].Fix
	if fix == nil || fix.Title != "Release `w`" || len(fix.Edits) != 2 {
		t.Fatalf("fix = %+v, want the defer and the close", fix)
	}
	if e := fix.Edits[0]; e.Start.Line != releaseLine(3) || e.Start.Col != 1 || e.Text != "    defer Writer.discard(w)\n" {
		t.Errorf("first edit = %+v", e)
	}
	if e := fix.Edits[1]; e.Start.Line != releaseLine(4) || e.Start.Col != 1 || e.Text != "    Writer.close(w)?\n" {
		t.Errorf("second edit = %+v", e)
	}
}
