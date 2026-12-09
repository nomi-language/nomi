package analysis_test

import (
	"fmt"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

type wantDiag struct {
	line, col int
	msg       string
}

// checkDiagnostics analyzes src and requires its diagnostics to be exactly
// want, in any order. An empty want requires the source to be accepted.
func checkDiagnostics(t *testing.T, src string, want []wantDiag) {
	t.Helper()
	errs := diagnosticsFor(t, src)
	got := map[string]bool{}
	for _, e := range errs {
		got[fmt.Sprintf("%d:%d: %s", e.Line, e.Col, diagText(e))] = true
	}
	for _, w := range want {
		key := fmt.Sprintf("%d:%d: %s", w.line, w.col, w.msg)
		if !got[key] {
			t.Errorf("missing diagnostic %s", key)
		}
		delete(got, key)
	}
	for k := range got {
		if len(want) == 0 {
			t.Errorf("the front end rejects this source, which must be accepted: %s", k)
		} else {
			t.Errorf("unexpected diagnostic %s", k)
		}
	}
}

func TestRecursiveRender_DisplayRendersItsReceiver(t *testing.T) {
	src := `import std::io

struct Foo
    name: String
end

impl Display for Foo
    fn to_string(foo: Foo) -> String
        a = Display.to_string(foo)
        b = Foo.to_string(foo)
        io.print(foo)
        same = foo
        c = foo |> Display.to_string()
        "${foo} ${same} ${a} ${b} ${c}"
    end
end

fn main()
    io.print(Foo{name: "a"})
end
`
	const disp = "calls Display.to_string(foo), the function being defined, so it never returns\nhelp: Debug.inspect(foo) renders its fields"
	const direct = "calls the function being defined with its own receiver, so it never returns\nhelp: Debug.inspect(foo) renders its fields"
	checkDiagnostics(t, src, []wantDiag{
		{9, 13, "Display.to_string(foo) " + direct},
		{10, 13, "Foo.to_string(foo) " + direct},
		{11, 9, "io.print(foo) " + disp},
		{13, 13, "Display.to_string(foo) " + direct},
		{14, 12, `"${foo}" ` + disp},
		{14, 19, `"${same}" ` + disp},
	})
}

func TestRecursiveRender_DebugRendersItsReceiver(t *testing.T) {
	src := `import std::io

struct Foo
    name: String
end

impl Debug for Foo
    fn inspect(foo: Foo) -> String
        io.inspect(foo)
        _ = dbg foo
        _ = Foo.inspect(foo)
        Debug.inspect(foo)
    end
end

fn main()
    io.inspect(Foo{name: "a"})
end
`
	const dbg = "calls Debug.inspect(foo), the function being defined, so it never returns"
	const direct = "calls the function being defined with its own receiver, so it never returns"
	checkDiagnostics(t, src, []wantDiag{
		{9, 9, "io.inspect(foo) " + dbg},
		{10, 13, "dbg foo " + dbg},
		{11, 13, "Foo.inspect(foo) " + direct},
		{12, 9, "Debug.inspect(foo) " + direct},
	})
}

// Rendering a field, another value of the same type, or the receiver through
// the other interface terminates, and stays legal.
func TestRecursiveRender_TerminatingRenderingsAreAccepted(t *testing.T) {
	src := `import std::io

enum Tree
    Leaf
    Node{left: Tree, value: Int, right: Tree}
end

impl Display for Tree
    fn to_string(tree: Tree) -> String
        case tree
            .Leaf -> "."
            .Node{left:, value:, right:} -> "(${left} ${value} ${right})"
        end
    end
end

struct Foo
    name: String
end

impl Display for Foo
    fn to_string(foo: Foo) -> String
        "Foo ${foo.name} ${Debug.inspect(foo)}"
    end
end

impl Debug for Foo
    fn inspect(foo: Foo) -> String
        "<${foo}>"
    end
end

fn main()
    io.print(Tree.Node{left: Tree.Leaf, value: 1, right: Tree.Leaf})
    io.print(Foo{name: "a"})
end
`
	checkDiagnostics(t, src, nil)
}

func TestUnconditionalRecursion_EveryPathRecurses(t *testing.T) {
	src := `import std::io

fn spin(x: Int) -> Int
    spin(x)
end

fn grow(x: Int) -> Int
    y = grow(x)
    y + 1
end

fn arms(x: Int) -> Int
    case x
        0 -> arms(x)
        _ -> arms(x)
    end
end

fn branches(x: Int, s: String) -> Int
    io.print(s)
    if x > 0 then 1 + branches(x, s) else branches(s:, x:) - 1
end

fn piped(x: Int) -> Int
    x |> piped()
end

struct Foo
    n: Int
end

impl Foo
    fn again(foo: Foo) -> Int
        Foo.again(foo)
    end
end

fn outer(x: Int) -> Int
    fn inner(y: Int) -> Int
        inner(y)
    end
    inner(x)
end

fn main()
    io.print(spin(1) + grow(1) + arms(1) + branches(1, "s") + piped(1) + Foo.again(Foo{n: 1}) + outer(1))
end
`
	const tail = "with the arguments it was given, so it never returns"
	checkDiagnostics(t, src, []wantDiag{
		{3, 4, "every path through spin calls spin(x) " + tail},
		{7, 4, "every path through grow calls grow(x) " + tail},
		{12, 4, "every path through arms calls arms(x) " + tail},
		{19, 4, "every path through branches calls branches(x, s) " + tail},
		{24, 4, "every path through piped calls piped(x) " + tail},
		{33, 8, "every path through again calls Foo.again(foo) " + tail},
		{39, 8, "every path through inner calls inner(y) " + tail},
	})
}

// A path that returns without the call, changed arguments, a call inside a
// lambda (returned, or handed to Iter.reduce as in spec §7 *Tail-call optimization*), a tail call
// after an effect (a deliberate loop) are all accepted.
func TestUnconditionalRecursion_TerminatingOrDeliberateIsAccepted(t *testing.T) {
	src := `import std::io

fn base(x: Int) -> Int
    if x == 0 then 0 else base(x)
end

fn countdown(x: Int) -> Int
    if x == 0 then 0 else countdown(x - 1)
end

fn unbounded(x: Int) -> Int
    unbounded(x - 1)
end

fn early(x: Int) -> Int
    if x > 0 then
        return 0
    end
    early(x)
end

fn tried(x: Int) -> Result<Int, String>
    _ = check(x)??
    tried(x)
end

fn check(x: Int) -> Result<Int, String>
    if x > 0 then Ok(x) else Err("no")
end

fn serve(x: Int) -> Int
    io.print(x)
    serve(x)
end

fn later(x: Int) -> (Int) -> Int
    fn n -> later(x)(n)
end

fn sum(xs: List<Int>) -> Int
    Iter.reduce(xs, 0, fn acc, _ -> acc + sum(xs))
end

fn main()
    io.print(base(0) + countdown(3) + early(1) + serve(0) + unbounded(0))
    io.print(tried(1))
    io.print(later(1)(2) + sum([]))
end
`
	checkDiagnostics(t, src, nil)
}

func TestUnconditionalRecursion_Code(t *testing.T) {
	errs := diagnosticsFor(t, `fn spin(x: Int) -> Int
    spin(x)
end

fn main()
    _ = spin(1)
end
`)
	var codes []string
	for _, e := range errs {
		codes = append(codes, e.Code)
	}
	if len(codes) != 1 || codes[0] != analysis.UnconditionalRecursionCode {
		t.Fatalf("codes = %v, want [%s]", codes, analysis.UnconditionalRecursionCode)
	}
}

// An `equal?`, `compare` or `hash` that compares or hashes its own arguments
// through the operator or call that dispatches back to it calls itself
// forever. `a == b` inside P's `equal?` passed the checker and was declined
// by the builder.
func TestRecursiveProtocol_OwnArgumentsAreRejected(t *testing.T) {
	src := `import std::io

struct P
    x: Int
end

impl Equatable for P
    fn equal?(a: P, b: P) -> Bool
        same = b
        a.x == b.x or a == b or b != a or Equatable.equal?(a, same) or P.equal?(b, a)
    end
end

impl Comparable for P
    fn compare(a: P, b: P) -> Ordering
        if a < b or b >= a then Ordering.Less else a |> Comparable.compare(b)
    end
end

impl Hashable for P
    fn hash(p: P) -> Int
        Hashable.hash(p) + P.hash(p)
    end
end

fn main()
    io.print(P{x: 1} == P{x: 2})
end
`
	const eq = " calls P's `equal?`, the function being defined, with its own arguments, so it calls itself forever\nhelp: compare the fields instead (`a.field == b.field`), or write `derive Equatable for P`"
	const cmp = " calls P's `compare`, the function being defined, with its own arguments, so it calls itself forever\nhelp: compare the fields instead (`Comparable.compare(a.field, b.field)`), or write `derive Comparable for P`"
	const hash = " calls P's `hash`, the function being defined, with its own arguments, so it calls itself forever\nhelp: hash the fields instead (`Hashable.hash(p.field)`), or write `derive Hashable for P`"
	checkDiagnostics(t, src, []wantDiag{
		{10, 23, "`a == b`" + eq},
		{10, 33, "`b != a`" + eq},
		{10, 43, "`Equatable.equal?(a, same)`" + eq},
		{10, 72, "`P.equal?(b, a)`" + eq},
		{16, 12, "`a < b`" + cmp},
		{16, 21, "`b >= a`" + cmp},
		{16, 52, "`Comparable.compare(a, b)`" + cmp},
		{22, 9, "`Hashable.hash(p)`" + hash},
		{22, 28, "`P.hash(p)`" + hash},
	})
}

// Comparing or hashing fields, including fields of the impl's own type, ends
// with the data and stays legal, as do comparisons of other types.
func TestRecursiveProtocol_FieldsAndOtherValuesAreAccepted(t *testing.T) {
	src := `import std::io

enum Tree
    Leaf
    Node(Tree, Int)
end

impl Equatable for Tree
    fn equal?(a: Tree, b: Tree) -> Bool
        case (a, b)
            (.Leaf, .Leaf) -> True
            (.Node(l, x), .Node(r, y)) -> x == y and l == r
            _ -> False
        end
    end
end

impl Comparable for Tree
    fn compare(a: Tree, b: Tree) -> Ordering
        case (a, b)
            (.Node(l, _), .Node(r, _)) -> if l < r then Ordering.Less else Comparable.compare(l, r)
            _ -> Ordering.Equal
        end
    end
end

impl Hashable for Tree
    fn hash(t: Tree) -> Int
        case t
            .Node(l, n) -> Hashable.hash(l) * 31 + Hashable.hash(n)
            .Leaf -> 0
        end
    end
end

fn main()
    t = Tree.Node(Tree.Leaf, 1)
    io.print(t == t)
    io.print(t < t)
    io.print(Hashable.hash(t))
end
`
	checkDiagnostics(t, src, nil)
}

func TestRecursiveProtocol_Code(t *testing.T) {
	errs := diagnosticsFor(t, `struct P
    x: Int
end

impl Equatable for P
    fn equal?(a: P, b: P) -> Bool
        a == b
    end
end

fn main()
    _ = P{x: 1} == P{x: 1}
end
`)
	var codes []string
	for _, e := range errs {
		codes = append(codes, e.Code)
	}
	if len(codes) != 1 || codes[0] != analysis.RecursiveProtocolCode {
		t.Fatalf("codes = %v, want [%s]", codes, analysis.RecursiveProtocolCode)
	}
}

// A default body that calls its own function on its receiver with its
// arguments unchanged reaches itself again, final or `open`: the body runs
// only for a receiver whose type does not write the function, and the same
// receiver dispatches the same way. Bare, interface-qualified and piped calls
// all count.
func TestUnconditionalRecursion_InterfaceDefaults(t *testing.T) {
	src := `import std::io

interface Shape
    fn area(value: self) -> Int
        area(value)
    end

    open fn size(value: self, scale: Int) -> Int
        n = Shape.size(value, scale)
        n + 1
    end

    fn piped(value: self) -> Int
        value |> piped()
    end
end

struct Dot end

impl Shape for Dot end

fn main()
    io.print(Shape.area(Dot{}) + Shape.size(Dot{}, 1) + Shape.piped(Dot{}))
end
`
	const tail = "with the arguments it was given, so it never returns"
	checkDiagnostics(t, src, []wantDiag{
		{4, 8, "every path through area calls Shape.area(value) " + tail},
		{8, 13, "every path through size calls Shape.size(value, scale) " + tail},
		{13, 8, "every path through piped calls Shape.piped(value) " + tail},
	})
}

// A default with a path that returns, a changed argument, another value of
// type self, or a tail call after an effect is accepted, as is one that
// calls another function of the interface.
func TestUnconditionalRecursion_InterfaceDefaultsThatReturnAreAccepted(t *testing.T) {
	src := `import std::io

interface Shape
    fn sides(value: self) -> Int

    fn base(value: self, n: Int) -> Int
        if n == 0 then sides(value) else base(value, n)
    end

    fn shrink(value: self, n: Int) -> Int
        shrink(value, n - 1)
    end

    fn other(value: self, next: self) -> Int
        other(next, value)
    end

    fn loud(value: self) -> Int
        io.print("again")
        loud(value)
    end

    open fn describe(value: self) -> String
        "${sides(value)} sides"
    end
end

struct Dot end

impl Shape for Dot
    fn sides(_value: Dot) -> Int
        0
    end
end

fn main()
    d = Dot{}
    io.print(Shape.base(d, 0) + Shape.shrink(d, 0) + Shape.other(d, d) + Shape.loud(d))
    io.print(Shape.describe(d))
end
`
	checkDiagnostics(t, src, nil)
}

// Functions that pass their parameters around a cycle on every path, in
// any order, until the first is called with the arguments it was given, are
// reported once, at the cycle's first function in source order. The cycle
// may run through impl functions and interface defaults, and an `open`
// default reports the cycle it starts.
func TestUnconditionalRecursion_MutualRecursion(t *testing.T) {
	src := `import std::io

fn ping(x: Int) -> Int
    pong(x)
end

fn pong(x: Int) -> Int
    ping(x)
end

fn a(x: Int, y: String) -> Int
    b(y, x)
end

fn b(p: String, q: Int) -> Int
    c(n: q, m: p)
end

fn c(n: Int, m: String) -> Int
    if n > 0 then a(n, m) + 1 else a(n, m) - 1
end

fn up(n: Int) -> Int
    down(n) + 1
end

struct Foo
    n: Int
end

impl Foo
    fn size(foo: Foo) -> Int
        measure(foo)
    end
end

fn measure(foo: Foo) -> Int
    m = Foo.size(foo)
    m * 2
end

fn down(n: Int) -> Int
    io.print(n)
    up(n) * 2
end

interface Shape
    fn first(value: self) -> Int
        second(value)
    end

    fn second(value: self) -> Int
        Shape.first(value)
    end

    open fn size(value: self) -> Int
        helper(value)
    end

    fn helper(value: self) -> Int
        size(value)
    end
end

struct Dot end

impl Shape for Dot end

fn main()
    io.print(ping(1) + a(1, "s") + up(1) + Foo.size(Foo{n: 1}))
    io.print(Shape.first(Dot{}) + Shape.size(Dot{}))
end
`
	const hint = "\nhelp: give one of them a path that returns without the call, or change an argument on the way"
	checkDiagnostics(t, src, []wantDiag{
		{3, 4, "ping calls pong, which calls ping with the same arguments, so neither returns" + hint},
		{11, 4, "a calls b, which calls c, which calls a with the same arguments, so none of them returns" + hint},
		{23, 4, "up calls down, which calls up with the same arguments, so neither returns" + hint},
		{32, 8, "Foo.size calls measure, which calls Foo.size with the same arguments, so neither returns" + hint},
		{48, 8, "Shape.first calls Shape.second, which calls Shape.first with the same arguments, so neither returns" + hint},
		{56, 13, "Shape.size calls Shape.helper, which calls Shape.size with the same arguments, so neither returns" + hint},
	})
	errs := diagnosticsFor(t, src)
	for _, e := range errs {
		if e.Code != analysis.UnconditionalRecursionCode {
			t.Errorf("%d:%d: code %q, want %q", e.Line, e.Col, e.Code, analysis.UnconditionalRecursionCode)
		}
	}
}

// A cycle through an `open` default loops only while that default's own
// body runs: called from elsewhere, it may run an implementor's function.
// So the cycle is reported at the default, wherever it is in the source.
func TestUnconditionalRecursion_OpenDefaultStartsItsCycle(t *testing.T) {
	src := `interface Shape
    fn helper(value: self) -> Int
        size(value)
    end

    open fn size(value: self) -> Int
        helper(value)
    end
end

struct Dot end

impl Shape for Dot end

fn main()
    _ = Shape.helper(Dot{})
end
`
	checkDiagnostics(t, src, []wantDiag{
		{6, 13, "Shape.size calls Shape.helper, which calls Shape.size with the same arguments, so neither returns" +
			"\nhelp: give one of them a path that returns without the call, or change an argument on the way"},
	})
}

// A cycle with a base case in either function, an argument changed on the
// way, a tail call after an effect, or a call through a lambda or a
// function value is accepted, as is even/odd recursion, and a cycle through
// an `open` default called from another function, which may run an
// implementor's own function.
func TestUnconditionalRecursion_MutualRecursionThatReturnsIsAccepted(t *testing.T) {
	src := `import std::io

fn based(x: Int) -> Int
    if x == 0 then 0 else other(x)
end

fn other(x: Int) -> Int
    based(x)
end

fn first(x: Int) -> Int
    second(x)
end

fn second(x: Int) -> Int
    if x == 0 then 0 else first(x)
end

fn shrink(n: Int) -> Int
    grow(n - 1)
end

fn grow(n: Int) -> Int
    shrink(n)
end

fn serve(x: Int) -> Int
    io.print(x)
    handle(x)
end

fn handle(x: Int) -> Int
    serve(x)
end

fn lambda(x: Int) -> Int
    f = fn n: Int -> back(n)
    f(x)
end

fn back(x: Int) -> Int
    lambda(x)
end

fn valued(x: Int) -> Int
    h = returned
    h(x)
end

fn returned(x: Int) -> Int
    valued(x)
end

fn even?(n: Int) -> Bool
    if n == 0 then True else odd?(n - 1)
end

fn odd?(n: Int) -> Bool
    if n == 0 then False else even?(n - 1)
end

interface Shape
    fn helper(value: self) -> Int
        size(value)
    end

    open fn size(_value: self) -> Int
        0
    end
end

struct Dot end

impl Shape for Dot
    fn size(_value: Dot) -> Int
        1
    end
end

fn main()
    io.print(based(0) + first(0) + shrink(0) + serve(0) + lambda(0) + valued(0))
    io.print(even?(4))
    io.print(Shape.helper(Dot{}))
end
`
	checkDiagnostics(t, src, nil)
}
