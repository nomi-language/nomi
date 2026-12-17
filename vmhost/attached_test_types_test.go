package vmhost

import (
	"bytes"
	"testing"
)

// A type declared in a `//!` test, on a declaration or on an impl's item,
// is typed as one declared in a `test` body is: its constructor's call has a
// type, a value wrapping it is locally determined, and an annotation names it.
const attachedTestTypes = `import std::io

struct User
    name: String

    //! type Tag String end
    //! t: Tag = Tag(User.greet(User{name: "a"}))
    //! Tag(s) = t
    //! io.print(s)
    //! assert t == Tag("hi a")
    fn greet(u: User) -> String
        "hi ${u.name}"
    end
end

//! type TraceId String end
//! traced = Some(TraceId("trace-123"))
//! io.inspect(traced)
//! assert traced == Some(TraceId("trace-123"))
fn answer() -> Int
    42
end
`

func TestAttachedTestTypes_Run(t *testing.T) {
	t.Setenv("NOMI_COLOR", "never")
	const name = "attached.nomi"
	p, err := LoadSource(name, attachedTestTypes)
	if err != nil {
		t.Fatalf("the front end or the builder rejects this: %v", err)
	}
	var buf bytes.Buffer
	rep := NewTestReport(&buf)
	p.Test(&buf, rep, name, TestOptions{}, func(n string) string { return TestName(name, n) })
	failed := rep.Summary()
	const want = `ok attached.nomi :: User.greet //! test lines 6-10
  hi a
ok attached.nomi :: answer //! test lines 16-19
  Some(TraceId("trace-123"))
test result: ok. 2 passed, 0 failed
`
	if got := buf.String(); failed || got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}

// An attached test is named by its owner: a function at file scope by its
// name, and a function of a type, in the type's body or in an impl block,
// as `Type.fn`. The cases run, so the builder's names are the front end's.
const attachedTestNames = `//! assert sharks(2) == 4
pub fn sharks(n: Int) -> Int
    n * 2
end

pub struct Place
    x: Int

    //! assert Place.toward(Place{x: 1}, 3).x == 4
    pub fn toward(place: Place, by: Int) -> Place
        {..place, x: place.x + by}
    end
end

interface Named
    fn name(value: self) -> String
end

impl Named for Place
    //! assert Named.name(Place{x: 1}) == "place 1"
    fn name(place: Place) -> String
        "place ${place.x}"
    end
end
`

func TestAttachedTestNames_NameATypesFunctionTypeDotFn(t *testing.T) {
	t.Setenv("NOMI_COLOR", "never")
	const name = "names.nomi"
	p, err := LoadSource(name, attachedTestNames)
	if err != nil {
		t.Fatalf("the front end or the builder rejects this: %v", err)
	}
	var buf bytes.Buffer
	rep := NewTestReport(&buf)
	p.Test(&buf, rep, name, TestOptions{}, func(n string) string { return TestName(name, n) })
	failed := rep.Summary()
	const want = `ok names.nomi :: sharks //! test line 1
ok names.nomi :: Place.toward //! test line 9
ok names.nomi :: Place.name //! test line 20
test result: ok. 3 passed, 0 failed
`
	if got := buf.String(); failed || got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}
