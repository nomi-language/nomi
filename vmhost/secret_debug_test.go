package vmhost_test

import (
	"bytes"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// A SessionKey's written Debug, `SessionKey(<hidden>)`, is how it renders
// on every route a program prints a value by Debug: `Debug.inspect`, `dbg`,
// and nested in a struct, a tuple, an Option, a List, a Map value, an
// enum payload and std's CookieStore. No Bytes literal, `<<...>>`, reaches
// the output.
func TestSecretDebug_ASessionKeyRendersNothingOfItself(t *testing.T) {
	got := runSourceOutput(t, `import
    std::io
    std::sessions.{CookieStore, SessionKey}
end

struct Wrap
    key: SessionKey
end

enum Holder
    One(SessionKey)
    Empty
end

fn main()
    key = SessionKey.derive("a test secret of 32 bytes or more")!
    io.print(Debug.inspect(key))
    dbg key
    io.print(Debug.inspect(Wrap{key: key}))
    io.print(Debug.inspect((key, 1)))
    io.print(Debug.inspect(Some(key)))
    io.print(Debug.inspect([key]))
    io.print(Debug.inspect({1 => key}))
    io.print(Debug.inspect(Holder.One(key)))
    io.print(Debug.inspect(CookieStore{key: key}))
end
`)
	want := `SessionKey(<hidden>)
dbg line 18: key = SessionKey(<hidden>)
Wrap{key: SessionKey(<hidden>)}
(SessionKey(<hidden>), 1)
Some(SessionKey(<hidden>))
[SessionKey(<hidden>)]
{1 => SessionKey(<hidden>)}
One(SessionKey(<hidden>))
CookieStore{key: SessionKey(<hidden>), previous_keys: [], name: "session", max_age: 336h, idle_timeout: None, secure: True, path: "/", domain: None}
`
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
	if strings.Contains(got, "<<") {
		t.Fatalf("a key's bytes reach the output:\n%s", got)
	}
}

// A SessionKey held as a `Debug` value renders through its written Debug,
// alone, in a List, an Option and a tuple of Debug, in a struct field
// typed Debug and as a parameter typed Debug. SessionKey is an opaque type
// of a std module lowered with the program, so its Debug body is the one
// the checker's record of `Debug.inspect` at SessionKey names, not one
// found by its kind in the shared stdlib's index.
func TestSecretDebug_ASessionKeyHeldAsDebugRendersItsOwnDebug(t *testing.T) {
	got := runSourceOutput(t, `import
    std::io
    std::sessions.SessionKey
end

struct Holder
    d: Debug
end

fn show(d: Debug) -> String
    Debug.inspect(d)
end

fn main()
    key = SessionKey.derive("a test secret of 32 bytes or more")!
    d: Debug = key
    io.print(Debug.inspect(d))
    ys: List<Debug> = [key]
    io.print(Debug.inspect(ys))
    o: Option<Debug> = Some(key)
    io.print(Debug.inspect(o))
    pair: (Debug, Int) = (key, 1)
    io.print(Debug.inspect(pair))
    io.print(Debug.inspect(Holder{d: key}))
    io.print(show(key))
end
`)
	want := `SessionKey(<hidden>)
[SessionKey(<hidden>)]
Some(SessionKey(<hidden>))
(SessionKey(<hidden>), 1)
Holder{d: SessionKey(<hidden>)}
SessionKey(<hidden>)
`
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}

// A SessionKey has no Display, so interpolating one is a compile error and
// no text of it reaches a String that way.
func TestSecretDebug_ASessionKeyHasNoDisplay(t *testing.T) {
	_, err := vmhost.LoadSource("main.nomi", `import
    std::io
    std::sessions.SessionKey
end

fn main()
    key = SessionKey.derive("a test secret of 32 bytes or more")!
    io.print("${key}")
end
`)
	if err == nil {
		t.Fatal("the front end accepts an interpolated SessionKey, which has no Display")
	}
	if want := "no impl of `Display` for `SessionKey`"; !strings.Contains(err.Error(), want) {
		t.Fatalf("the rejection does not say %q:\n%v", want, err)
	}
}

// A failed assertion's `values:` rows render a std type through the type's
// written Debug, at any depth, as they render a program's own type: a
// SessionKey reads `SessionKey(<hidden>)` alone, in a List and in std's
// CookieStore, a signatures PrivateKey reads its kind, not its key's
// bytes, and a Duration reads `5s`. These modules are lowered once for the
// process and linked into the program, so the rows depend on the shared
// modules recording their written Debug bodies.
func TestSecretDebug_AFailedAssertionsRowsUseStdsWrittenDebug(t *testing.T) {
	t.Setenv("NOMI_COLOR", "never")
	const name = "secret_test.nomi"
	p, err := vmhost.LoadSource(name, `import
    std::duration.Duration
    std::sessions.{CookieStore, SessionKey}
    std::signatures.PrivateKey
end

test "a key"
    key = SessionKey.derive("a test secret of 32 bytes or more")!
    other = SessionKey.derive("another secret of 32 bytes or more")!
    assert key == other
end

test "a key held deeper"
    key = SessionKey.derive("a test secret of 32 bytes or more")!
    store = CookieStore{key: key}
    assert [Some(key)] == [] or [store] == []
end

test "std's other written Debug"
    private = PrivateKey.from_ed25519_seed(String.to_bytes("0123456789abcdef0123456789abcdef"))!
    span = Duration.seconds(5)
    assert [private] == [] or span == Duration.seconds(6)
end
`)
	if err != nil {
		t.Fatalf("the front end rejects the tests: %v", err)
	}
	var buf bytes.Buffer
	rep := vmhost.NewTestReport(&buf)
	p.Test(&buf, rep, name, vmhost.TestOptions{}, func(n string) string { return vmhost.TestName(name, n) })
	rep.Summary()
	want := `FAIL secret_test.nomi :: a key
  line 10: assertion failed
    assert key == other
    values:
      key
        = SessionKey(<hidden>)
      other
        = SessionKey(<hidden>)
FAIL secret_test.nomi :: a key held deeper
  line 16: assertion failed
    assert [Some(key)] == [] or [store] == []
    values:
      [Some(key)]
        = [Some(SessionKey(<hidden>))]
      [Some(key)] == []
        = False
      [store]
        = [CookieStore{domain: None, idle_timeout: None, key: SessionKey(<hidden>), max_age: 336h, name: "session", path: "/", previous_keys: [], secure: True}]
      [store] == []
        = False
FAIL secret_test.nomi :: std's other written Debug
  line 22: assertion failed
    assert [private] == [] or span == Duration.seconds(6)
    values:
      [private]
        = [PrivateKey(Ed25519)]
      [private] == []
        = False
      span
        = 5s
      Duration.seconds(6)
        = 6s
      span == Duration.seconds(6)
        = False
test result: FAILED. 0 passed, 3 failed
`
	got := buf.String()
	if got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
	if strings.Contains(got, "<<") {
		t.Fatalf("a key's bytes reach the report:\n%s", got)
	}
}
