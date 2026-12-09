package vmhost

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// The literals of a subtype of a struct and of a subtype of an enum (spec
// §3 *Literal forms*, §4 *Literals, `try_from` and `unchecked`*): the
// struct's literal, named, unnamed or headed by the subtype's own name,
// and the enum's variants, each checked against every rule on the
// subtype's chain when the program is compiled.

const structSubtypes = `struct Point
    x: Int
    y: Int = 7
end

subtype Right Point
    when fn p -> p.x >= 0
end

subtype Far Right
    when fn p -> p.x > 100
end

struct Span
    low:  Int
    high: Int
    when fn s -> s.low <= s.high
end

subtype Tight Span
    when fn s -> s.high - s.low < 3
end

struct Box<T>
    item: T
    n:    Int
end

subtype Full<T> Box<T>
    when fn b -> b.n > 0
end

subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

struct Server
    port: Port
    name: String
end

subtype Local Server
    when fn s -> s.name == "localhost"
end

type Wrapped Point end

subtype Good Wrapped
    when fn Wrapped(p) -> p.x == p.y
end

type Checked Point
    when fn p -> p.y > 0
end

subtype Line List<Point>
    when fn ps -> List.length(ps) == 2
end

subtype Named Map<String, Point>
    when fn m -> Map.size(m) == 1
end

subtype Twin (Point, Point)
    when fn t -> t.first.x == t.second.x
end

struct Segment
    from: Point
    to:   Point
    when fn s -> s.from != s.to
end

enum Shape
    Circle(Float)
    Square {side: Float}
    Dot
end

subtype Round Shape
    when fn s -> not (s is .Square{..})
end

subtype Boxy Shape
    when fn s -> s is .Square{..}
end

subtype Shapes List<Shape>
    when fn ss -> List.length(ss) < 4
end

enum Wrap<T>
    Held(T)
    Empty
end

subtype Filled<T> Wrap<T>
    when fn w -> w is .Held(_)
end

subtype Present<T> Option<T>
    when fn o -> Option.some?(o)
end

fn take(r: Right) -> Int
    r.x
end

fn held<T>(b: Full<T>) -> T
    b.item
end

`

// Every form runs: the subtype's name in front of the braces, the struct's
// literal and the unnamed literal where the subtype is expected and in the
// call form, a field left to its default, a subtype of a subtype, of a
// validated struct, of a generic struct and of a type over a struct, a
// field of a subtype type, and a struct literal as an element, a map's
// value, a tuple's item and a validated struct's field.
func TestSubtype_AStructSubtypesLiteralsRun(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+structSubtypes+`fn main()
    io.inspect(Right{x: 1, y: 2})
    a: Right = Point{x: 2}
    io.inspect(a)
    b: Right = {x: 3}
    io.inspect(b)
    io.inspect(Right(Point{x: 4}))
    io.inspect(Right({x: 5}))
    io.inspect(take(Point{x: 6}))
    io.inspect(take({x: 7}))
    io.inspect(Far{x: 101})
    f: Far = Point{x: 102}
    io.inspect(f)
    io.inspect(Tight{low: 1, high: 2})
    t: Tight = Span{low: 3, high: 4}
    io.inspect(t)
    io.inspect(Tight(Span{low: 5, high: 6}))
    io.inspect(Full{item: "a", n: 1})
    fb: Full<Int> = Box{item: 1, n: 2}
    io.inspect(fb)
    io.inspect(Full(Box{item: 1.5, n: 3}))
    io.inspect(held(Box{item: "held", n: 1}))
    io.inspect(Local{port: 8080, name: "localhost"})
    g: Good = Wrapped(Point{x: 1, y: 1})
    io.inspect(g)
    io.inspect(Good(Wrapped(Point{x: 2, y: 2})))
    io.inspect(Checked(Point{x: 1, y: 1}))
    io.inspect(Checked({x: 1, y: 3}))
    l: Line = [Point{x: 1, y: 2}, {x: 3}]
    io.inspect(l)
    io.inspect(Line[Point{x: 1}, {x: 3, y: 4}])
    nm: Named = {"a" => Point{x: 1}}
    io.inspect(nm)
    tw: Twin = (Point{x: 1}, Point{x: 1, y: 9})
    io.inspect(tw)
    io.inspect(Segment{from: Point{x: 1}, to: {x: 2}})
    rs: List<Right> = [Point{x: 1}, {x: 2}, Right{x: 3}]
    io.inspect(rs)
    o: Option<Right> = Some(Point{x: 1})
    io.inspect(o)
end
`)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`Point{x: 1, y: 2}`,
		`Point{x: 2, y: 7}`,
		`Point{x: 3, y: 7}`,
		`Point{x: 4, y: 7}`,
		`Point{x: 5, y: 7}`,
		`6`,
		`7`,
		`Point{x: 101, y: 7}`,
		`Point{x: 102, y: 7}`,
		`Span{low: 1, high: 2}`,
		`Span{low: 3, high: 4}`,
		`Span{low: 5, high: 6}`,
		`Box{item: "a", n: 1}`,
		`Box{item: 1, n: 2}`,
		`Box{item: 1.5, n: 3}`,
		`"held"`,
		`Server{port: 8080, name: "localhost"}`,
		`Wrapped(Point{x: 1, y: 1})`,
		`Wrapped(Point{x: 2, y: 2})`,
		`Checked(Point{x: 1, y: 1})`,
		`Checked(Point{x: 1, y: 3})`,
		`[Point{x: 1, y: 2}, Point{x: 3, y: 7}]`,
		`[Point{x: 1, y: 7}, Point{x: 3, y: 4}]`,
		`{"a" => Point{x: 1, y: 7}}`,
		`(Point{x: 1, y: 7}, Point{x: 1, y: 9})`,
		`Segment{from: Point{x: 1, y: 7}, to: Point{x: 2, y: 7}}`,
		`[Point{x: 1, y: 7}, Point{x: 2, y: 7}, Point{x: 3, y: 7}]`,
		`Some(Point{x: 1, y: 7})`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

// Every form of a literal of a subtype of an enum runs: a variant named
// through its enum or by a leading dot, with a payload, with none and
// struct-shaped, where the subtype is expected and in the call form, of a
// generic enum, and a variant as an element.
func TestSubtype_AnEnumSubtypesLiteralsRun(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+structSubtypes+`fn main()
    a: Round = .Circle(1.0)
    io.inspect(a)
    b: Round = Shape.Circle(2.0)
    io.inspect(b)
    c: Round = .Dot
    io.inspect(c)
    d: Round = Shape.Dot
    io.inspect(d)
    io.inspect(Round(.Circle(3.0)))
    io.inspect(Round(Shape.Circle(4.0)))
    io.inspect(Round(.Dot))
    io.inspect(Round(Shape.Dot))
    e: Boxy = .Square{side: 1.0}
    io.inspect(e)
    f: Boxy = Shape.Square{side: 2.0}
    io.inspect(f)
    io.inspect(Boxy(.Square{side: 3.0}))
    io.inspect(Boxy(Shape.Square{side: 4.0}))
    g: Filled<Int> = .Held(1)
    io.inspect(g)
    io.inspect(Filled(Wrap.Held("a")))
    h: Present<Int> = Some(3)
    io.inspect(h)
    io.inspect(Present(Some("x")))
    ss: Shapes = [.Dot, .Circle(1.0), Shape.Square{side: 2.0}]
    io.inspect(ss)
    io.inspect(Shapes[.Square{side: 1.0}, Shape.Dot])
    rs: List<Round> = [.Dot, Shape.Circle(5.0)]
    io.inspect(rs)
    o: Option<Round> = Some(.Circle(6.0))
    io.inspect(o)
end
`)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`Circle(1.0)`,
		`Circle(2.0)`,
		`Dot`,
		`Dot`,
		`Circle(3.0)`,
		`Circle(4.0)`,
		`Dot`,
		`Dot`,
		`Square{side: 1.0}`,
		`Square{side: 2.0}`,
		`Square{side: 3.0}`,
		`Square{side: 4.0}`,
		`Held(1)`,
		`Held("a")`,
		`Some(3)`,
		`Some("x")`,
		`[Dot, Circle(1.0), Square{side: 2.0}]`,
		`[Square{side: 1.0}, Dot]`,
		`[Dot, Circle(5.0)]`,
		`Some(Circle(6.0))`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

// Each form whose literal breaks a rule on the subtype's chain is the one
// error at the literal that names the rule.
func TestSubtype_AStructOrEnumSubtypesLiteralsAreCheckedWhenTheProgramIsCompiled(t *testing.T) {
	const right = "this Right literal breaks its rule: `fn p -> p.x >= 0` is false"
	const round = "`fn s -> not (s is .Square{..})` is false"
	for _, tc := range []struct{ name, body, want string }{
		{"the subtype's name in front of the braces", "    dbg Right{x: -1}\n", right},
		{"the struct's literal where the subtype is expected", "    a: Right = Point{x: -1}\n    dbg a\n", right},
		{"the unnamed literal where the subtype is expected", "    a: Right = {x: -1}\n    dbg a\n", right},
		{"the struct's literal in the call form", "    dbg Right(Point{x: -1})\n", right},
		{"an argument", "    dbg take({x: -1})\n", right},
		{"an element", "    rs: List<Right> = [Point{x: 1}, {x: -2}]\n    dbg rs\n", right},
		{"an argument of a generic call", "    o: Option<Right> = Some(Point{x: -1})\n    dbg o\n", right},
		{"a subtype of a subtype, its own rule", "    dbg Far{x: 5}\n", "this Far literal breaks its rule: `fn p -> p.x > 100` is false"},
		{"a subtype of a subtype, its parent's rule", "    dbg Far{x: -5}\n",
			"this Far literal breaks the rule of Right, a supertype of it: `fn p -> p.x >= 0` is false"},
		{"a subtype of a validated struct, the struct's rule", "    dbg Tight{low: 3, high: 1}\n",
			"this Tight literal breaks the rule of Span, a supertype of it: `fn s -> s.low <= s.high` is false"},
		{"a subtype of a validated struct, its own rule", "    dbg Tight{low: 1, high: 9}\n",
			"this Tight literal breaks its rule: `fn s -> s.high - s.low < 3` is false"},
		{"a validated struct's literal where its subtype is expected", "    t: Tight = Span{low: 1, high: 9}\n    dbg t\n",
			"this Tight literal breaks its rule: `fn s -> s.high - s.low < 3` is false"},
		{"a generic struct", "    dbg Full{item: \"a\", n: 0}\n", "this Full<String> literal breaks its rule: `fn b -> b.n > 0` is false"},
		{"a field of a subtype type", "    dbg Local{port: 0, name: \"localhost\"}\n", "0 is not a Port: `fn p -> p >= 1 and p <= 65535` is false"},
		{"a struct with a field of a subtype type", "    dbg Local{port: 80, name: \"remote\"}\n",
			"this Local literal breaks its rule: `fn s -> s.name == \"localhost\"` is false"},
		{"the base a type over a struct", "    g: Good = Wrapped(Point{x: 1, y: 2})\n    dbg g\n",
			"this Good literal breaks its rule: `fn Wrapped(p) -> p.x == p.y` is false"},
		{"a validated type over a struct", "    dbg Checked(Point{x: 1, y: 0})\n", "this Checked literal breaks its rule: `fn p -> p.y > 0` is false"},
		{"struct literals as elements", "    l: Line = [Point{x: 1}]\n    dbg l\n", "this Line literal breaks its rule: `fn ps -> List.length(ps) == 2` is false"},
		{"struct literals as a tuple's items", "    t: Twin = (Point{x: 1}, Point{x: 2})\n    dbg t\n",
			"this Twin literal breaks its rule: `fn t -> t.first.x == t.second.x` is false"},
		{"struct literals as a validated struct's fields", "    dbg Segment{from: Point{x: 1}, to: {x: 1}}\n",
			"this Segment literal breaks its rule: `fn s -> s.from != s.to` is false"},
		{"a dot-leading struct-shaped variant", "    r: Round = .Square{side: 1.0}\n    dbg r\n", "this Round literal breaks its rule: " + round},
		{"a qualified struct-shaped variant in the call form", "    dbg Round(Shape.Square{side: 1.0})\n", "this Round literal breaks its rule: " + round},
		{"a variant with a payload", "    b: Boxy = .Circle(1.0)\n    dbg b\n", "this Boxy literal breaks its rule: `fn s -> s is .Square{..}` is false"},
		{"a variant with no payload", "    b: Boxy = .Dot\n    dbg b\n", ".Dot is not a Boxy: `fn s -> s is .Square{..}` is false"},
		{"a qualified variant with no payload in the call form", "    dbg Boxy(Shape.Dot)\n", "Shape.Dot is not a Boxy: `fn s -> s is .Square{..}` is false"},
		{"a generic enum's variant", "    f: Filled<Int> = .Empty\n    dbg f\n", ".Empty is not a Filled<Int>: `fn w -> w is .Held(_)` is false"},
		{"a prelude variant", "    p: Present<Int> = None\n    dbg p\n", "None is not a Present<Int>: `fn o -> Option.some?(o)` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, structSubtypes+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A literal that leaves out a field takes the field's default, which is
// any expression. A default the compiler can evaluate to the value the
// program builds is part of the literal, and one with effects is not: the
// literal is refused, since the rule would be checked on another value.
func TestSubtype_AStructSubtypesLiteralTakesAConstantDefault(t *testing.T) {
	const decls = `import std::io

fn noisy() -> Int
    io.print("stamping")
    1
end

fn quiet() -> Int
    40 + 2
end

struct Stamp
    n:  Int
    at: Int = noisy()
end

struct Calm
    n:  Int
    at: Int = quiet()
end

subtype Late Stamp
    when fn s -> s.n > 0
end

subtype Quiet Calm
    when fn s -> s.at == 42
end

`
	p, err := LoadSource("main", decls+"fn main()\n    dbg Quiet{n: 1}\nend\n")
	if err != nil {
		t.Fatalf("the literal is refused, and its default computes the same value in every run: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	if want := "dbg line 31: Quiet{n: 1} = Calm{n: 1, at: 42}\n"; out.String() != want {
		t.Errorf("output = %q, want %q", out.String(), want)
	}
	const want = "this Late literal cannot be checked when the program is compiled: it leaves out a field whose default has effects (noisy calls io.print)"
	ds := literalDiagnostics(t, decls+"fn main()\n    dbg Late{n: 1}\nend\n")
	if len(ds) != 1 || ds[0].Message != want || ds[0].Code != InvalidSubtypeCode {
		t.Fatalf("diagnostics = %v, want one reading %q", ds, want)
	}
	// With the field written the literal is checked.
	if _, err := LoadSource("main", decls+"fn main()\n    dbg Late{n: 1, at: 2}\nend\n"); err != nil {
		t.Errorf("the literal that writes the field is refused: %v", err)
	}
}

// A subtype of another file's struct takes that struct's literal under
// each name, another file's subtype is named through its module, and a
// literal that would build an opaque struct outside its file is refused as
// the struct's own literal is.
func TestSubtype_AnotherFilesStructsAndOpaqueOnes(t *testing.T) {
	const lib = `pub struct Point
    x: Int
    y: Int = 7
end

pub subtype Right Point
    when fn p -> p.x >= 0
end

pub struct Box<T>
    item: T
    n:    Int
end

pub subtype Full<T> Box<T>
    when fn b -> b.n > 0
end

pub opaque struct Secret
    n: Int
end

pub subtype Big Secret
    when fn s -> s.n > 10
end

pub fn big() -> Big
    Big{n: 11}
end

pub fn size(b: Big) -> Int
    b.n
end
`
	load := func(t *testing.T, imports, body string) (*Program, error) {
		dir := t.TempDir()
		for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": "import lib\n" + imports + "\nsubtype Near lib.Right\n    when fn p -> p.x < 10\nend\n\nfn main()\n" + body + "end\n"} {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		return Load(filepath.Join(dir, "main.nomi"))
	}
	p, err := load(t, "import lib.{Point, Right}\n", "    a: lib.Right = lib.Point{x: 3}\n    b: Right = {x: 4}\n    dbg (lib.Right{x: 1}, Right{x: 2}, a, b, Right(Point{x: 5}), Near{x: 6})\n"+
		"    dbg (lib.Full{item: 1, n: 1}, lib.size(lib.big()))\n    Right{x:, y: _} = a\n    dbg x\n")
	if err != nil {
		t.Fatalf("the program does not load, and a subtype of another file's struct takes that struct's literals: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := "dbg line 11: (lib.Right{x: 1}, Right{x: 2}, a, b, Right(Point{x: 5}), Near{x: 6}) = " +
		"(Point{x: 1, y: 7}, Point{x: 2, y: 7}, Point{x: 3, y: 7}, Point{x: 4, y: 7}, Point{x: 5, y: 7}, Point{x: 6, y: 7})\n" +
		"dbg line 12: (lib.Full{item: 1, n: 1}, lib.size(lib.big())) = (Box{item: 1, n: 1}, 11)\n" +
		"dbg line 14: x = 3\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
	const secret = "constructor of opaque type 'Secret' is private to `lib.nomi` — use an exported constructor function"
	for _, tc := range []struct{ name, body, want string }{
		{"the subtype's name in front of the braces", "    dbg lib.Big{n: 12}\n", secret},
		{"the struct's literal where the subtype is expected", "    s: lib.Big = lib.Secret{n: 12}\n    dbg s\n", secret},
		{"the unnamed literal where the subtype is expected", "    s: lib.Big = {n: 12}\n    dbg s\n", secret},
		{"the struct's literal in the call form", "    dbg lib.Big(lib.Secret{n: 12})\n", secret},
		{"a literal that breaks another file's rule", "    dbg lib.Right{x: -1}\n", "this Right literal breaks its rule: `fn p -> p.x >= 0` is false"},
		{"a literal that breaks this file's rule over another file's", "    dbg Near{x: 60}\n", "this Near literal breaks its rule: `fn p -> p.x < 10` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, err := load(t, "", tc.body)
			if err == nil {
				t.Fatalf("the program loads; want %q", tc.want)
			}
			var ds Diagnostics
			if !errors.As(err, &ds) {
				t.Fatalf("the load failed with %T %v; want diagnostics", err, err)
			}
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A subtype of a struct named in front of a brace pattern tests its rule
// over a value of the struct and takes the value apart: in a `case`, a
// pattern `if`, a binding with `else`, an `is` test and a parameter, and
// it narrows the value where it matched.
func TestSubtype_AStructSubtypesNamedPatternRuns(t *testing.T) {
	p, err := LoadSource("main", structSubtypes+`fn side(p: Point) -> String
    case p
        Far{x:, y: _}   -> "far ${x}"
        Right{x: 0, y:} -> "on the axis at ${y}"
        Right{x:, y:}   -> "right ${x} ${y}"
        {x:, y: _}      -> "left ${x}"
    end
end

fn sum(Right{x:, y:}) -> Int
    x + y
end

fn item(b: Box<String>) -> String
    if Full{item:, n: _} = b then item else "empty"
end

fn keep(p: Point) -> Option<Right>
    Right{x: _, y: _} as r = p else return None
    Some(r)
end

fn main()
    dbg side(Point{x: 500})
    dbg side(Point{x: 0, y: 3})
    dbg side(Point{x: 4, y: 5})
    dbg side(Point{x: -4, y: 5})
    dbg sum(Right{x: 3, y: 4})
    dbg item(Box{item: "a", n: 1})
    dbg item(Box{item: "a", n: 0})
    dbg keep(Point{x: 1})
    dbg keep(Point{x: -1})
    p = Point{x: 9}
    if p is Right{x: 9, y: _} then dbg take(p)
end
`)
	if err != nil {
		t.Fatalf("the front end rejects this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 136: side(Point{x: 500}) = "far 500"`,
		`dbg line 137: side(Point{x: 0, y: 3}) = "on the axis at 3"`,
		`dbg line 138: side(Point{x: 4, y: 5}) = "right 4 5"`,
		`dbg line 139: side(Point{x: -4, y: 5}) = "left -4"`,
		`dbg line 140: sum(Right{x: 3, y: 4}) = 7`,
		`dbg line 141: item(Box{item: "a", n: 1}) = "a"`,
		`dbg line 142: item(Box{item: "a", n: 0}) = "empty"`,
		`dbg line 143: keep(Point{x: 1}) = Some(Point{x: 1, y: 7})`,
		`dbg line 144: keep(Point{x: -1}) = None`,
		`dbg line 146: take(p) = 9`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}
