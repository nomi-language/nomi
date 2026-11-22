package analysis_test

import (
	"regexp"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// generatedName is a name the compiler writes into a synthesized body
// (`__value_email`, `__a0`), which no source writes and no diagnostic
// should show.
var generatedName = regexp.MustCompile(`\b__[A-Za-z0-9_]+`)

// TestUnknownType_IsTheOneError holds that a type name that names nothing
// is reported once, where it is written, and that nothing reached from it
// reports again: a field of that type, a derive over the field, a payload,
// a distinct type's inner type, a refinement's base, a type argument.
//
// Each row was a cascade. `email: Maybe<String>` under `derive FromJson`
// printed the unknown type a second time at the struct (the derived body's
// copy of the field's type, resolved again), `Changes has no field 'email'`
// (the field was dropped from the struct), `the type of '__value_email' is
// not determined` at line 1432043520 (the derived body's binding, reported
// after the walk that moves a synthesized position to its declaration),
// and a missing impl for `Maybe`.
//
// missingImpl names the one cascade left: CheckDeriveBounds records what a
// derive demands of each part before the parts' types are resolved, so the
// missing-impl check still asks for an impl of the name the part writes.
// A fix removes the field from the rows it fixes.
func TestUnknownType_IsTheOneError(t *testing.T) {
	cases := []struct {
		name      string
		src       string
		line, col int
		// missingImpl is the interface the program's coherence check still
		// demands of the unknown name, or "" when it demands none.
		missingImpl string
	}{
		{
			name: "a field of a misspelled generic type under derive FromJson",
			src: `import std::json.FromJson

struct Changes
    email: Maybe<String>
end

derive FromJson for Changes

fn main()
end
`,
			line: 4, col: 12, missingImpl: "FromJson",
		},
		{name: "a field under derive Equatable", src: fieldUnder("Equatable"), line: 2, col: 12, missingImpl: "Equatable"},
		{name: "a field under derive Hashable", src: fieldUnder("Hashable"), line: 2, col: 12, missingImpl: "Hashable"},
		{name: "a field under derive Comparable", src: fieldUnder("Comparable"), line: 2, col: 12, missingImpl: "Comparable"},
		{name: "a field under derive Debug", src: fieldUnder("Debug"), line: 2, col: 12},
		{name: "a field under derive Display", src: fieldUnder("Display"), line: 2, col: 12, missingImpl: "Display"},
		{name: "a field under derive ToJson", src: "import std::json.ToJson\n\n" + fieldUnder("ToJson"), line: 4, col: 12, missingImpl: "ToJson"},
		{name: "a field under derive FromJson", src: "import std::json.FromJson\n\n" + fieldUnder("FromJson"), line: 4, col: 12, missingImpl: "FromJson"},
		{
			name: "a List of an unknown type under derive FromJson",
			src: `import std::json.FromJson

struct Changes
    emails: List<Nope>
end

derive FromJson for Changes

fn main()
end
`,
			line: 4, col: 18, missingImpl: "FromJson",
		},
		{
			name: "an Option of an unknown type under derive FromJson",
			src: `import std::json.FromJson

struct Changes
    email: Option<Nope>
end

derive FromJson for Changes

fn main()
end
`,
			line: 4, col: 19, missingImpl: "FromJson",
		},
		{
			name: "a payload under derive FromJson",
			src: `import std::json.FromJson

enum Change
    Email(Nope)
    Nothing
end

derive FromJson for Change

fn main()
end
`,
			line: 4, col: 11, missingImpl: "FromJson",
		},
		{
			name: "a record variant's field under derive Equatable",
			src: `enum Change
    Email{address: Nope}
    Nothing
end

derive Equatable for Change

fn main()
end
`,
			line: 2, col: 20, missingImpl: "Equatable",
		},
		{
			name: "a distinct type's inner type under derive FromJson",
			src: `import std::json.FromJson

type Id Nope

derive FromJson for Id

fn main()
end
`,
			line: 3, col: 9, missingImpl: "FromJson",
		},
		{
			name: "a refinement's base",
			src: `refine Port Nope when fn p -> p > 0

fn open(port: Port) -> Port
    port
end

fn main()
    _ = open
end
`,
			line: 1, col: 13,
		},
		{
			name: "a field set by a literal, read and matched",
			src: `struct Changes
    email: Nope
    name: String
end

fn name_of(Changes{email:, name:}) -> String
    _ = email
    name
end

fn main()
    c = Changes{email: 1, name: "a"}
    _ = c.email
    _ = name_of(c)
end
`,
			line: 2, col: 12,
		},
		{
			name: "a type argument whose call's result a pattern binds",
			src: `fn none<T>() -> Option<T>
    None
end

fn main()
    Some(v) = none<Nope>() else return
    _ = v
end
`,
			line: 6, col: 20,
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if _, perrs := parser.ParseWithRecovery(lexer.Lex(tc.src)); len(perrs) > 0 {
				t.Fatalf("the row does not parse: %v", perrs)
			}
			fa, errs := buildAndCheckProject(t, tc.src)
			errs = append(errs, analysis.FinalizeCoherence(fa)...)
			lines := strings.Count(tc.src, "\n")
			var rest []analysis.TypeError
			found, missing := 0, 0
			for _, e := range errs {
				if e.Line < 1 || e.Line > lines {
					t.Errorf("a diagnostic reports line %d, outside the source's 1..%d: %v", e.Line, lines, e)
				}
				if name := generatedName.FindString(e.Message); name != "" {
					t.Errorf("a diagnostic names %s, which the compiler wrote: %v", name, e)
				}
				switch {
				case e.Code == analysis.UnknownTypeCode && e.Line == tc.line && e.Col == tc.col:
					found++
				case tc.missingImpl != "" && strings.HasPrefix(e.Message, "no impl of `"+tc.missingImpl+"` for `"):
					missing++
				default:
					rest = append(rest, e)
				}
			}
			if found != 1 {
				t.Errorf("want the unknown type reported once at %d:%d, got it %d times: %v", tc.line, tc.col, found, errs)
			}
			if tc.missingImpl != "" && missing != 1 {
				t.Errorf("want the pinned missing impl of %s once, got it %d times; a fix removes the row's missingImpl: %v", tc.missingImpl, missing, errs)
			}
			for _, e := range rest {
				t.Errorf("a diagnostic beside the unknown type: %v", e)
			}
		})
	}
}

// fieldUnder is a struct with a field of a type that names nothing, and a
// derive of iface for it.
func fieldUnder(iface string) string {
	return `struct Changes
    email: Nope
end

derive ` + iface + ` for Changes

fn main()
end
`
}
