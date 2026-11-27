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
	const src = `type Kvs<K, V> Map<K, V>

struct Box<T>
    item: T
    n:    Int
end

subtype Full<T> Box<T> when fn b -> b.n > 0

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
		`dbg line 23: x = Kvs({"n" => 1})`,
		`dbg line 27: y = Box{item: 2, n: 1}`,
		`dbg line 31: z = Box{item: 3, n: 1}`,
		`dbg line 35: w = Box{item: 3, n: 1}`,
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
