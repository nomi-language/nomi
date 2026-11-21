package analysis_test

import "testing"

// A call commits a Commit value when it is the protocol's function, by the
// declaration its callee names: `Commit.commit(w)` and `Writer.commit(w)`
// do. A program's own function named `commit` is not std's; read by the
// name, it took the commit's place and the writer's work was discarded
// with no error.
func TestResourceIdentity_AProgramCommitIsNoCommit(t *testing.T) {
	expectReleaseErrors(t, `fn keep(path: String) -> Result<Unit, Error>
    w = fs.create(path, mode: .ReplaceAtomically)?
    defer Writer.discard(w)
    Commit.commit(w)?
    Ok(Unit)
end

fn keep_too(path: String) -> Result<Unit, Error>
    w = fs.create(path, mode: .ReplaceAtomically)?
    defer Writer.discard(w)
    Writer.commit(w)?
    Ok(Unit)
end
`)
	expectReleaseErrors(t, `fn commit(_w: Writer) -> Result<Unit, Error>
    Ok(Unit)
end

fn save(path: String) -> Result<Unit, Error>
    w = fs.create(path, mode: .ReplaceAtomically)?
    defer Writer.discard(w)
    commit(w)?
    Ok(Unit)
end
`, at(9, 5, "`w` is discarded here: this path returns without `Writer.close(w)?`"))
}

// A deferred release is the discarding one when it is the protocol's
// function, by its declaration: `defer Release.release(w)` discards a
// writer, so the path commits. A program's own `release` is not std's;
// read by the name, a `defer` of it was taken for the discard.
func TestResourceIdentity_AProgramReleaseIsNoDiscard(t *testing.T) {
	expectReleaseErrors(t, `fn save(path: String) -> Result<Unit, Error>
    w = fs.create(path, mode: .ReplaceAtomically)?
    defer Release.release(w)
    Ok(Unit)
end
`, at(4, 5, "`w` is discarded here: this path returns without `Writer.close(w)?`"))
	expectReleaseErrors(t, `fn release(w: Writer)
    Writer.close_quietly(w)
end

fn save(path: String) -> Result<Unit, Error>
    w = fs.create(path, mode: .ReplaceAtomically)?
    defer release(w)
    Ok(Unit)
end
`)
}

// A return of std's `Err` or `None` leaves by failing, by the variant the
// checker resolved: under `import std::results.Result.{Err as Fail}`,
// `return Fail(...)` is one, which a `defer on error` covers; read by the
// name, it was taken for a normal return that leaked the reader.
func TestResourceIdentity_StdErrUnderAnotherNameFails(t *testing.T) {
	expectReleaseErrors(t, `import std::results.Result.{Err as Fail}

fn first(path: String, want: Bool) -> Result<Reader, String>
    Ok(r) = fs.open(path) else return Fail("no file")
    defer on error Reader.close_quietly(r)
    if not want then return Fail("unwanted")
    Ok(r)
end
`)
}

// A program enum's variant named `Err` is no failure: returning it is a
// normal return, which leaks the reader. Read by the name, it was taken
// for a failure and the leak went unreported.
func TestResourceIdentity_AProgramErrVariantIsNoFailure(t *testing.T) {
	expectReleaseErrors(t, `enum Opened
    Got Reader
    Err String
end

fn first(path: String, want: Bool) -> Opened
    Ok(r) = fs.open(path) else return Opened.Err("no file")
    if not want then return Opened.Err("unwanted")
    Opened.Got(r)
end
`, at(8, 0, "`r` leaks here: this path returns without handing it on or releasing it; call `Reader.close_quietly(r)` before the return"))
}
