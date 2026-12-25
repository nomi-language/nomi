package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

const thingFile = `pub struct Thing
    n: Int
end

pub interface Alpha
    fn go(x: self) -> Int
end

pub interface Beta
    fn go(x: self) -> Int
end

impl Alpha for Thing
    fn go(x: Thing) -> Int
        x.n + 1
    end
end
`

// `Thing.go` is ambiguous when Thing implements two interfaces that each
// declare `go`, whether or not the calling file can name either interface:
// here the second impl is in a third file and the caller imports only Thing.
func TestTypeQualifiedCall_AmbiguousThroughAnImplTheCallerCannotSee(t *testing.T) {
	const want = "type 'Thing' impl 'Alpha' and 'Beta', which each declare 'go' — type-qualified 'Thing.go(...)' is ambiguous"
	entry := "import\n    beta\n    thing.Thing\nend\n\nfn main()\n    _ = beta.touch()\n    _ = Thing.go(Thing{n: 3})\nend\n"
	siblings := map[string]string{
		"thing": thingFile,
		"beta":  "import thing.{Beta, Thing}\n\nimpl Beta for Thing\n    fn go(x: Thing) -> Int\n        x.n + 2\n    end\nend\n\npub fn touch() -> Int\n    2\nend\n",
	}
	errs := checkTypedLiteralProject(t, entry, siblings)
	found := false
	for _, e := range errs {
		if strings.Contains(e.Message, want) {
			found = true
		}
	}
	if !found {
		t.Fatalf("want %q, got %v", want, errs)
	}
}

// Another file's own `Thing`, implementing `Beta` with a `go`, is a different
// type, so it does not make this file's `Thing.go` ambiguous.
func TestTypeQualifiedCall_ASameNamedTypeElsewhereIsNoRival(t *testing.T) {
	entry := "import\n    other\n    thing.Thing\nend\n\nfn main()\n    _ = other.touch()\n    _ = Thing.go(Thing{n: 3})\nend\n"
	siblings := map[string]string{
		"thing": thingFile,
		"other": "pub struct Thing\n    m: Int\nend\n\npub interface Beta\n    fn go(x: self) -> Int\nend\n\nimpl Beta for Thing\n    fn go(x: Thing) -> Int\n        x.m\n    end\nend\n\npub fn touch() -> Int\n    Beta.go(Thing{m: 2})\nend\n",
	}
	for _, e := range checkTypedLiteralProject(t, entry, siblings) {
		if strings.Contains(e.Message, "is ambiguous") {
			t.Fatalf("another file's Thing was counted as this Thing's rival: %s", e.Error())
		}
	}
}

// shoutyFile implements two interfaces for std types: one function in each
// shares its name with a function the type declares itself, and returns
// another type, so a call's result says which of the two it reached.
// `bracketed` is an impl's alone.
const shoutyFile = `pub interface Shouty
    fn uppercase(value: self) -> Int
    fn bracketed(value: self) -> Int
end

pub interface Sized
    fn length(value: self) -> String
end

impl Shouty for String
    fn uppercase(_s: String) -> Int
        1
    end

    fn bracketed(s: String) -> Int
        uppercase(s)
    end
end

impl Sized for List<Int>
    fn length(_xs: List<Int>) -> String
        "sized"
    end
end
`

// `String.uppercase` is the function String declares itself in a file whose
// impl for String writes an `uppercase`, and in one that imports the impl:
// called, as a pipe stage and as a function value. The impl's is reached
// through its interface and through a bound on it, and by its type where
// the type declares no function of the name. A type with a declaring file
// (List) and a primitive, whose type carries none (String), answer alike.
func TestTypeQualifiedCall_ATypesOwnFunctionBeatsAProgramsImpl(t *testing.T) {
	uses := []struct{ name, stmt, reject string }{
		{"own function", `_x: String = String.uppercase("abc")`, ""},
		{"own function in a pipe", `_x: String = "abc" |> String.uppercase()`, ""},
		{"own function as a value", `_x: (String) -> String = String.uppercase`, ""},
		{"own function of a generic type", `_x: Int = List.length([1, 2])`, ""},
		{"own function at another instance", `_x: Int = List.length(["a"])`, ""},
		{"through the interface", `_x: Int = Shouty.uppercase("abc")`, ""},
		{"through the interface at List<Int>", `_x: String = Sized.length([1, 2])`, ""},
		{"no own function of the name", `_x: Int = String.bracketed("abc")`, ""},
		{"the impl's type", `_x: Int = String.uppercase("abc")`, "expected Int, got String"},
		{"the impl's type for a generic type", `_x: String = List.length([1, 2])`, "expected String, got PositiveInt"},
	}
	for _, u := range uses {
		body := "\nfn main()\n    " + u.stmt + "\nend\n"
		for where, errs := range map[string]func() []analysis.TypeError{
			"the impl's file": func() []analysis.TypeError {
				return checkTypedLiteralProject(t, shoutyFile+body, nil)
			},
			"a file that imports it": func() []analysis.TypeError {
				entry := "import\n    shouty\n    shouty.{Shouty, Sized}\nend\n" + body
				return checkTypedLiteralProject(t, entry, map[string]string{"shouty": shoutyFile})
			},
		} {
			t.Run(u.name+" in "+where, func(t *testing.T) {
				var got []analysis.TypeError
				for _, e := range errs() {
					// This harness reports the prelude's variant imports,
					// at synthesized lines.
					if !analysis.IsSynthesizedLine(e.Line) && !strings.Contains(e.Message, "is unused") {
						got = append(got, e)
					}
				}
				if u.reject != "" {
					expectErrorContaining(t, got, u.reject)
					return
				}
				if len(got) != 0 {
					t.Fatalf("`%s` is refused: %v", u.stmt, got)
				}
			})
		}
	}
}
