package analysis_test

import (
	"slices"
	"testing"
)

// A brace literal that takes type arguments from where it stands (a named
// empty map, a struct subtype's literal, a generic struct's literal) takes
// them from the type its own position expects. An expression checked with
// no expected type inside one checked with one, the subject of a `case`
// under an annotated binding, has none: the outer type is not its own.

const positionExpectedDecls = `type Kvs<K, V> Map<K, V> end

struct Box<T>
    item: T
    n:    Int
end

subtype Full<T> Box<T>
    when fn b -> b.n > 0
end

fn size(k: Kvs<Float, Float>) -> Int
    Kvs(m) = k
    Map.size(m)
end

fn width(b: Box<String>) -> Int
    String.length(b.item)
end

`

func TestBraceLiteral_ANestedLiteralDoesNotTakeAnOuterExpectedType(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		records    []string
	}{
		{"a named empty map in a case subject", `x: Kvs<String, Int> = case (Kvs{}, 1)
        (k, n) -> Kvs{"n" => n + size(k)}
    end
    dbg x`, nil},
		{"a struct subtype's literal as a case subject", `x: Full<Int> = case Full{item: "a", n: 1}
        Box{item: _, n: _} -> Full{item: 2, n: 1}
    end
    dbg x`, []string{"Full<Int>: Full<Int>", "Full<String>: Full<String>"}},
		{"a struct subtype's literal in a case subject", `x: Full<Int> = case (Full{item: "a", n: 1}, 1)
        (b, _) -> if width(b) > 0 then Full{item: 1, n: 1} else Full{item: 2, n: 1}
    end
    dbg x`, nil},
		{"a generic struct's literal in a case subject", `x: Box<Int> = case (Box{item: fn s: String -> String.length(s), n: 1}, "ab")
        (b, s) -> Box{item: b.item(s), n: 1}
    end
    dbg x`, nil},
		// The type its own position expects still decides each.
		{"a named empty map where its instance is expected", `x: Kvs<String, Int> = Kvs{}
    dbg x`, nil},
		{"a struct subtype's literal where its instance is expected", `x: Full<Float> = Full{item: 1.5, n: 1}
    dbg x`, []string{"Full<Float>: Full<Float>"}},
		{"a generic struct's literal where its instance is expected", `x: Box<(Int) -> Int> = Box{item: fn y -> y + 1, n: 1}
    dbg x.item(2)`, nil},
		{"a generic struct's call form where its instance is expected", `x: Box<(Int) -> Int> = Box({item: fn y -> y + 1, n: 1})
    dbg x.item(2)`, nil},
		{"through the arm of a case, which passes its type on", `x: Kvs<String, Int> = case 1
        _ -> Kvs{}
    end
    dbg x`, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(positionExpectedDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if tc.records != nil {
				if got := recordedChecks(fa); !slices.Equal(got, tc.records) {
					t.Errorf("recorded %q, want %q", got, tc.records)
				}
			}
		})
	}
}

// A lambda in a generic struct's literal gets its parameter's type from the
// instance the literal's own position expects. With none there, the
// parameter has no type, whatever an outer expression is expected to be.
func TestBraceLiteral_ANestedLambdaTakesNoParameterTypeFromOutside(t *testing.T) {
	const body = `x: Box<Int> = case (Box{item: fn s -> String.length(s), n: 1}, "ab")
        (b, s) -> Box{item: b.item(s), n: 1}
    end
    dbg x`
	_, errs := checkSubtypeLits(positionExpectedDecls + "fn main()\n    " + body + "\nend\n")
	const want = "cannot infer type for parameter s"
	if len(errs) == 0 {
		t.Fatalf("the checker admits a lambda whose parameter no position types; want %q", want)
	}
	if len(errs) != 1 || errs[0].Message != want {
		t.Fatalf("errors %v, want the one %q", errs, want)
	}
}

// A checked literal whose handler leaves type arguments open, std/http's
// `Route<P>`, takes them from the type its own position expects, as a brace
// literal does. With none there it is typed by its text, a String field per
// wildcard, whatever an outer expression is expected to be.

const typedLiteralPositionDecls = `import std::http.Route

fn takes(r: Route<{id: String}>) -> String
    "${Route.path_with(r, {id: "x"})}"
end

`

func TestTypedLiteral_ANestedLiteralDoesNotTakeAnOuterExpectedType(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"in a case subject under an annotated binding", `x: Route<{id: Int}> = case (Route"GET /users/{id}", "/users/x")
        (r, s) -> if takes(r) == s then Route"GET /a/{id}" else Route"GET /b/{id}"
    end
    dbg x`},
		{"in a case subject inside a lambda's body", `f: () -> Route<{id: Int}> = fn -> case (Route"GET /users/{id}", "/users/x")
        (r, s) -> if takes(r) == s then Route"GET /a/{id}" else Route"GET /b/{id}"
    end
    dbg f()`},
		{"in a case subject that is a tuple's part", `t: (Route<{id: Int}>, Int) = (
        case (Route"GET /users/{id}", "/users/x")
            (r, s) -> if takes(r) == s then Route"GET /a/{id}" else Route"GET /b/{id}"
        end,
        2,
    )
    dbg t.first`},
		// The type its own position expects still decides each.
		{"where its instance is expected", `x: Route<{id: Int}> = Route"GET /users/{id}"
    dbg x`},
		{"in parentheses where its instance is expected", `x: Route<{id: Int}> = (Route"GET /users/{id}")
    dbg x`},
		{"an untagged literal where its instance is expected", `x: Route<{id: Int}> = "GET /users/{id}"
    dbg x`},
		{"through the arm of a case, which passes its type on", `x: Route<{id: Int}> = case 1
        _ -> Route"GET /users/{id}"
    end
    dbg x`},
		{"an argument", `dbg takes(Route"GET /users/{id}")`},
		{"with no expected type, by its text", `r = Route"GET /users/{id}"
    dbg takes(r)`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, errs := checkSubtypeLits(typedLiteralPositionDecls + "fn main()\n    " + tc.body + "\nend\n"); len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
		})
	}
}

// A nested literal is the type its text gives it, so one handed on as the
// outer expression's value is a mismatch there: the annotation around the
// `case` does not reach into its subject.
func TestTypedLiteral_ANestedLiteralKeepsTheTypeOfItsText(t *testing.T) {
	const body = `x: Route<{id: Int}> = case (Route"GET /users/{id}", 1)
        (r, _) -> r
    end
    dbg x`
	_, errs := checkSubtypeLits(typedLiteralPositionDecls + "fn main()\n    " + body + "\nend\n")
	const want = "type mismatch: expected Route<{id: Int}>, got Route<{id: String}>"
	if len(errs) == 0 {
		t.Fatalf("the checker admits a route of String parameters where one of Int parameters is expected; want %q", want)
	}
	if len(errs) != 1 || errs[0].Message != want {
		t.Fatalf("errors %v, want the one %q", errs, want)
	}
}
