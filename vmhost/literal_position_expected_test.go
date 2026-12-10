package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A brace literal that takes type arguments from where it stands takes
// them from its own position. Checked with no expected type inside an
// expression that has one, a named empty map, a struct subtype's literal
// and a generic struct's literal are each solved by their own parts and
// uses, and the program runs.
func TestBraceLiteral_ANestedLiteralIsTypedByItsOwnPosition(t *testing.T) {
	const src = `type Kvs<K, V> Map<K, V> end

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

fn main()
    x: Kvs<String, Int> = case (Kvs{}, 1)
        (k, n) -> Kvs{"n" => n + size(k)}
    end
    dbg x
    y: Full<Int> = case Full{item: "a", n: 1}
        Box{item: _, n: _} -> Full{item: 2, n: 1}
    end
    dbg y
    z: Full<Int> = case (Full{item: "ab", n: 1}, 1)
        (b, _) -> if width(b) > 1 then Full{item: 3, n: 1} else Full{item: 4, n: 1}
    end
    dbg z
    w: Box<Int> = case (Box{item: fn s: String -> String.length(s), n: 1}, "abc")
        (b, s) -> Box{item: b.item(s), n: 1}
    end
    dbg w
end
`
	p, err := LoadSource("main", src)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 25: x = Kvs({"n" => 1})`,
		`dbg line 29: y = Box{item: 2, n: 1}`,
		`dbg line 33: z = Box{item: 3, n: 1}`,
		`dbg line 37: w = Box{item: 3, n: 1}`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	// A lambda no position types is the checker's error, never a body the
	// builder is handed and declines.
	const untyped = `struct Box<T>
    item: T
    n:    Int
end

fn main()
    w: Box<Int> = case (Box{item: fn s -> String.length(s), n: 1}, "abc")
        (b, s) -> Box{item: b.item(s), n: 1}
    end
    dbg w
end
`
	ds := literalDiagnostics(t, untyped)
	if len(ds) != 1 || ds[0].Message != "cannot infer type for parameter s" {
		t.Errorf("diagnostics = %v, want one reading %q", ds, "cannot infer type for parameter s")
	}
}

// A checked literal whose handler leaves type arguments open, std/http's
// `Route<P>`, takes them from its own position too. In the subject of a
// `case` it has no expected type and is typed by its text, a String per
// wildcard, under a binding, a lambda and a tuple part that each expect a
// route of Int parameters, and the program runs.
func TestTypedLiteral_ANestedLiteralIsTypedByItsOwnPosition(t *testing.T) {
	const decls = `import std::http.Route

fn takes(r: Route<{id: String}>) -> String
    "${Route.path_with(r, {id: "x"})}"
end

fn link(r: Route<{id: Int}>) -> String
    "${Route.path_with(r, {id: 7})}"
end

`
	const sound = `fn main()
    x: Route<{id: Int}> = case (Route"GET /users/{id}", "/users/x")
        (r, s) -> if takes(r) == s then Route"GET /a/{id}" else Route"GET /b/{id}"
    end
    dbg link(x)
    f: () -> Route<{id: Int}> = fn -> case (Route"GET /users/{id}", "/users/y")
        (r, s) -> if takes(r) == s then Route"GET /c/{id}" else Route"GET /d/{id}"
    end
    dbg link(f())
    t: (Route<{id: Int}>, Int) = (
        case (Route"GET /users/{id}", "/users/x")
            (r, s) -> if takes(r) == s then Route"GET /e/{id}" else Route"GET /f/{id}"
        end,
        2,
    )
    dbg link(t.first)
    y: Route<{id: Int}> = "GET /g/{id}"
    dbg link(y)
end
`
	p, err := LoadSource("main", decls+sound)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 15: link(x) = "/a/7"`,
		`dbg line 19: link(f()) = "/d/7"`,
		`dbg line 26: link(t.first) = "/e/7"`,
		`dbg line 28: link(y) = "/g/7"`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	// The nested literal handed on as the outer value is a mismatch: the
	// annotation does not reach into the subject.
	const leaked = `fn main()
    x: Route<{id: Int}> = case (Route"GET /users/{id}", 1)
        (r, _) -> r
    end
    dbg link(x)
end
`
	const mismatch = "type mismatch: expected Route<{id: Int}>, got Route<{id: String}>"
	ds := literalDiagnostics(t, decls+leaked)
	if len(ds) != 1 || ds[0].Message != mismatch {
		t.Errorf("diagnostics = %v, want one reading %q", ds, mismatch)
	}
}
