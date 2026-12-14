package vmhost_test

import (
	"bytes"
	"context"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// Each capture (`&(&1 > 2)`, `&(0..&1)`, `&(-&1)`, `&Point{x: &1, y: 0}`,
// `&(&1, 0)`) runs as the lambda it stands for, in each place a function
// value stands: a callback, a pipe stage's argument, an annotated binding,
// a struct field and a generic call.
func TestCaptureFunc_Runs(t *testing.T) {
	got := runSourceOutput(t, `import std::io

struct Point
    x: Int
    y: Int
end

struct Box<T>
    v: T
end

struct Rule
    name: String
    keep: (Int) -> Bool
end

enum Shape
    Circle {radius: Float}
    Dot
end

fn above<T>(xs: List<T>, min: T) -> List<T> where T: Comparable
    xs |> Iter.filter(&(&1 > min)) |> Iter.to_list()
end

fn apply(xs: List<Int>, label: String = "applied", f: (Int) -> Int) -> List<Int>
    io.print(label)
    xs |> Iter.map(f) |> Iter.to_list()
end

fn main()
    io.inspect([1, 2, 3] |> Iter.filter(&(&1 > 2)) |> Iter.to_list())
    io.inspect([-1, 2] |> Iter.filter(&(0 < &1)) |> Iter.to_list())
    io.inspect([1, 2, 3] |> Iter.map(&(&1 * 2)) |> Iter.to_list())
    add: (Int, Int) -> Int = &(&1 + &2)
    io.inspect(add(2, 3))
    less: (Int, Int) -> Int = &(&1 - &2)
    io.inspect(less(10, 3))
    io.inspect([10, 21] |> Iter.map(&(&1 / 5)) |> Iter.to_list())
    io.inspect([10, 21] |> Iter.map(&Int.remainder(&1, 5)) |> Iter.to_list())
    io.inspect(["a", "b"] |> Iter.filter(&(&1 != "a")) |> Iter.to_list())
    io.inspect([1, 2, 3] |> Iter.filter(&(2 >= &1)) |> Iter.to_list())
    io.inspect([1, 2, 3] |> Iter.filter(&(&1 <= 1)) |> Iter.count())
    io.inspect([1, 2] |> Iter.filter(&(&1 == 2)) |> Iter.count())
    io.inspect(["a", "b"] |> Iter.map(&(&1 + "!")) |> String.join(","))
    io.inspect([[1], [2]] |> Iter.map(&(&1 + [0])) |> Iter.to_list())
    io.inspect([Set[1]] |> Iter.map(&(&1 + Set[9])) |> Iter.to_list())
    upto: (Int) -> Range<Int> = &(0..&1)
    io.inspect(upto(3) |> Iter.to_list())
    io.inspect([2, 3] |> Iter.map(&(1..=&1)) |> Iter.map(Iter.count) |> Iter.to_list())
    io.inspect([1, -2] |> Iter.map(&(-&1)) |> Iter.to_list())
    io.inspect([True, False] |> Iter.filter(&(not &1)) |> Iter.count())
    mk: (Int) -> Point = &Point{x: &1, y: 0}
    io.inspect(mk(5))
    io.inspect(mk(x: 6))
    swap: (Int, Int) -> Point = &Point{y: &1, x: &2}
    io.inspect(swap(1, 2))
    anon: (Int) -> Point = &{x: &1, y: 7}
    io.inspect(anon(3))
    box: (String) -> Box<String> = &Box{v: &1}
    io.inspect(box("b"))
    io.inspect([1.5] |> Iter.map(&Shape.Circle{radius: &1}) |> Iter.to_list())
    circle: (Float) -> Shape = &.Circle{radius: &1}
    io.inspect(circle(2.5))
    io.inspect([1, 2] |> Iter.map(&(&1, "n")) |> Iter.to_list())
    pair: (Int, String) -> (Int, String) = &(&1, &2)
    io.inspect(pair(1, "a"))
    io.inspect([1, 5] |> Iter.filter(&(&1 > 2)) |> Iter.to_list())
    rule = Rule{name: "big", keep: &(&1 > 10)}
    io.inspect(rule.keep(11))
    io.inspect(above([1, 5, 9], 4))
    io.inspect(apply([1, 2], &(&1 * 10)))
    wrapped: Option<(Int) -> Int> = Some(&(&1 + 1))
    io.inspect(Option.map(wrapped, fn f -> f(1)))
end
`)
	want := `[3]
[2]
[2, 4, 6]
5
7
[2, 4]
[0, 1]
["b"]
[1, 2]
1
1
"a!,b!"
[[1, 0], [2, 0]]
[Set[1, 9]]
[0, 1, 2]
[2, 3]
[-1, 2]
1
Point{x: 5, y: 0}
Point{x: 6, y: 0}
Point{x: 2, y: 1}
Point{x: 3, y: 7}
Box{v: "b"}
[Circle{radius: 1.5}]
Circle{radius: 2.5}
[(1, "n"), (2, "n")]
(1, "a")
[5]
True
[5, 9]
applied
[10, 20]
Some(2)
`
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}

// A partial capture's written arguments run in the order its call would run
// them, positionals and then named arguments, each in written order, as the
// equivalent lambda's do, whatever slots they fill.
func TestCaptureFunc_APartialRunsItsArgumentsInCallOrder(t *testing.T) {
	got := runSourceOutput(t, `import std::io

fn g(s: String) -> String
    io.print("eval ${s}")
    s
end

fn f(a: String, b: String, c: String) -> String
    a + b + c
end

fn main()
    p = &f(b: g("b"), a: g("a"), c: &1)
    io.print(p("c"))
    q = &f(g("a"), c: g("c"), b: &1)
    io.print(q("b"))
end
`)
	want := "eval b\neval a\nabc\neval a\neval c\nabc\n"
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}

// A capture's body is evaluated on each call, as the equivalent lambda's
// is: nothing runs when the capture is made.
func TestCaptureFunc_EvaluatesItsBodyOnEachCall(t *testing.T) {
	got := runSourceOutput(t, `import std::io

struct Point
    x: Int
    y: Int
end

fn noisy(n: Int) -> Int
    io.print("noisy ${n}")
    n
end

fn main()
    big: (Int) -> Bool = &(&1 > noisy(2))
    mk: (Int) -> Point = &Point{y: noisy(4), x: &1}
    io.print("made")
    io.inspect(big(1))
    io.inspect(big(3))
    io.inspect(mk(1))
    io.inspect(mk(2))
end
`)
	want := "made\nnoisy 2\nFalse\nnoisy 2\nTrue\nnoisy 4\nPoint{x: 1, y: 4}\nnoisy 4\nPoint{x: 2, y: 4}\n"
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}

// The function a capture makes is its body, which `&` marks: a call, a
// parenthesized expression or a literal. `Some(&(&1 + 1))` holds a
// function, where `&Some(&1 + 1)` is one; a capture called directly is
// called where it is written; a `then` stage applies one to the piped
// value.
func TestCaptureFunc_TheBodyIsWhatTheAmpersandMarks(t *testing.T) {
	got := runSourceOutput(t, `import std::io

struct Point
    x: Int
    y: Int
end

struct Order
    total: Int
end

fn f(a: Int, b: Int) -> Int
    a * 10 + b
end

fn divide(x: Int, y: NonZeroInt) -> Int
    x / y
end

fn g(h: (Int) -> Int) -> Int
    h(-5)
end

fn main()
    xs = [-1, 2, 3]
    io.inspect(Iter.map(xs, &(&1 * 2 + 1)) |> Iter.to_list())
    io.inspect(Iter.filter(xs, &(Int.remainder(&1, 2) == 0)) |> Iter.to_list())
    io.inspect(Iter.map(xs, &Int.max(&1, 0)) |> Iter.to_list())
    io.inspect(Iter.map(xs, &(Int.max(&1, 0) + 1)) |> Iter.to_list())
    io.inspect(g(&Int.max(&1, 0)))
    t = (&Int.max(&1, 0), 1)
    io.inspect(t.first(-3))
    io.inspect(Iter.map(xs, &Point{x: &1, y: 0}) |> Iter.to_list())
    mul: (Int, Int) -> Int = &(&1 * &2)
    io.inspect(mul(3, 4))
    io.inspect((&f(2, &1))(4))
    io.inspect(10 |> then &divide(100, &1))
    big = [Order{total: 50}, Order{total: 150}] |> Iter.filter(&(&1.total > 100)) |> Iter.count()
    io.inspect(big)
    io.inspect(xs |> Iter.map(&(-&1 + 1)) |> Iter.to_list())
    sq = xs |> Iter.map(&(f(&1, 1) - 1)) |> Iter.to_list()
    io.inspect(sq)
    held: Option<(Int) -> Int> = Some(&(&1 + 1))
    io.inspect(Option.map(held, fn h -> h(1)))
    wrap: (Int) -> Option<Int> = &Some(&1 + 1)
    io.inspect(wrap(1))
end
`)
	want := `[-1, 5, 7]
[2]
[0, 2, 3]
[1, 3, 4]
0
0
[Point{x: -1, y: 0}, Point{x: 2, y: 0}, Point{x: 3, y: 0}]
12
24
10
1
[2, -1, -2]
[-10, 20, 30]
Some(2)
Some(2)
`
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}

// Numbered parameters: one used twice, parameters in another order, one no
// `&N` names (`&(&2 * 10)`, and a partial ignoring the parameter past its
// own), and a partial capture's parameter names and defaults.
func TestCaptureFunc_Numbering(t *testing.T) {
	got := runSourceOutput(t, `import std::io

struct Point
    x: Int
    y: Int
end

struct Order
    total: Int
end

fn f(a: Int, b: Int) -> Int
    a * 10 + b
end

fn divide(x: Int, y: NonZeroInt) -> Int
    x / y
end

fn g(h: (Int) -> Int) -> Int
    h(-5)
end

fn connect(host: String, port: Int = 8080, timeout: Int = 30) -> String
    "${host}:${port}/${timeout}"
end

fn main()
    xs = [-1, 2, 3]
    io.inspect(Iter.map(xs, &(&1 * 2 + 1)) |> Iter.to_list())
    io.inspect(Iter.filter(xs, &(Int.remainder(&1, 2) == 0)) |> Iter.to_list())
    io.inspect(Iter.map(xs, &Int.max(&1, 0)) |> Iter.to_list())
    io.inspect(Iter.map(xs, &(Int.max(&1, 0) + 1)) |> Iter.to_list())
    io.inspect(g(&Int.max(&1, 0)))
    t = (&Int.max(&1, 0), 1)
    io.inspect(t.first(-3))
    io.inspect(Iter.map(xs, &Point{x: &1, y: 0}) |> Iter.to_list())
    mul: (Int, Int) -> Int = &(&1 * &2)
    io.inspect(mul(3, 4))
    sq: (Int) -> Int = &(&1 * &1)
    io.inspect(sq(5))
    rev: (Int, Int) -> Int = &f(&2, &1)
    io.inspect(rev(1, 2))
    second: (Int, Int) -> Int = &(&2 * 10)
    io.inspect(second(1, 2))
    only_second: (Int, Int) -> Int = &(&2)
    io.inspect(only_second(1, 2))
    first_in_f: (Int, Int) -> Int = &f(&1, 9)
    io.inspect(first_in_f(4, 5))
    io.inspect((&f(2, &1))(4))
    io.inspect(10 |> then &divide(100, &1))
    big = [Order{total: 50}, Order{total: 150}] |> Iter.filter(&(&1.total > 100)) |> Iter.count()
    io.inspect(big)
    inc = &f(1, &1)
    io.inspect(inc(2))
    c = &connect(&1, port: &2)
    io.print(c("h", 1))
    io.print(c("h"))
    io.print(c(port: 80, host: "x"))
    mk: (Int) -> Point = &Point{x: &1, y: 0}
    io.inspect(mk(x: 7))
end
`)
	want := `[-1, 5, 7]
[2]
[0, 2, 3]
[1, 3, 4]
0
0
[Point{x: -1, y: 0}, Point{x: 2, y: 0}, Point{x: 3, y: 0}]
12
25
21
20
2
49
24
10
1
12
h:1/30
h:8080/30
x:80/30
Point{x: 7, y: 0}
`
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}

// A partial capture of an operator interface's function (`&Int.add(7, &1)`)
// is a function of its open operands, typed by the impl its written operand
// and the expected parameter choose, so a generic std callee such as
// `Option.map` solves its result type from it. Before, the checker gave the
// capture no type, and `Option.map`'s `U` stayed open: "this call to
// `Option.map` is not supported yet". Each case is its own program, since a
// program's first decline hides the rest.
func TestCaptureFunc_AnOperatorFunctionsPartialIsAFunctionOfItsOpenOperands(t *testing.T) {
	cases := []struct{ expr, want string }{
		{"Option.map(Some(2), &Int.add(7, &1))", "Some(9)"},
		{"Option.map(Some(2), &Int.add(&1, 7))", "Some(9)"},
		{"Option.map(Some(2), &Int.subtract(7, &1))", "Some(5)"},
		{"Option.map(Some(2), &Int.subtract(&1, 7))", "Some(-5)"},
		{"Option.map(Some(2), &Int.multiply(7, &1))", "Some(14)"},
		{"Option.map(Some(2), &Int.divide(10, &1))", "Some(5)"},
		{"Option.map(Some(2.5), &Float.add(1.0, &1))", "Some(3.5)"},
		{"Option.map(Some(2.5), &Float.divide(&1, 2.0))", "Some(1.25)"},
		{"Result.map(ok(), &Int.add(7, &1))", "Ok(9)"},
		{"Result.map(ok(), &Int.multiply(&1, 3))", "Ok(6)"},
		{"Result.map_err(err(), &Int.add(7, &1))", "Err(11)"},
		{"Result.map_err(err(), &Int.subtract(&1, 1))", "Err(3)"},
		{"Iter.reduce([1, 2, 3], 10, &Int.subtract(&2, &1))", "-8"},
		{"(&Int.add(7, &1))(1)", "8"},
		// Int's `/` takes a NonZeroInt divisor: a NonZeroInt reaches
		// `Divide<NonZeroInt, Int>`.
		{"nz(4) |> Option.map(&Int.divide(12, &1))", "Some(3)"},
		{"Option.map(nz(4), &Int.divide(12, &1))", "Some(3)"},
		{"nz(4) |> Option.to_result(\"zero\") |> Result.map(&Int.divide(12, &1))", "Ok(3)"},
		{"nz(0) |> Option.to_result(\"zero\") |> Result.map(&Int.divide(12, &1))", "Err(\"zero\")"},
		{"nz(4) |> Option.flat_map(fn d -> Option.map(Some(20), &Int.divide(&1, d)))", "Some(5)"},
		// With nothing expected, the left operand of `Int.subtract` is Int.
		{"(&Int.subtract(&1, 1))(9)", "8"},
	}
	for _, c := range cases {
		t.Run(c.expr, func(t *testing.T) {
			src := `import
    std::io
end

fn ok() -> Result<Int, String>
    Ok(2)
end

fn err() -> Result<Int, Int>
    Err(4)
end

fn nz(n: Int) -> Option<NonZeroInt>
    NonZeroInt.option_from(n)
end

fn main()
    _ = (ok(), err(), nz(1))
    io.inspect(` + c.expr + `)
end
`
			p, err := vmhost.LoadSource("main.nomi", src)
			if err != nil {
				t.Fatalf("the front end rejects the program: %v", err)
			}
			if u := p.Unsupported(); u != nil {
				t.Fatalf("the program does not lower: %v", u)
			}
			var out bytes.Buffer
			if err := p.Run(context.Background(), &out, nil, false); err != nil {
				t.Fatalf("run: %v", err)
			}
			if got := strings.TrimSpace(out.String()); got != c.want {
				t.Fatalf("output %q, want %q", got, c.want)
			}
		})
	}
}

// A capture with no `&N` is a function of no parameters: a call, a call
// under `must`, a parenthesized expression, a string and a construction
// each run when the function is called, once per call and never when it is
// made, as `fn -> body` does. It runs where a `() -> T` is expected, a
// task's body and a user function's parameter among them, and with nothing
// expected.
func TestCaptureFunc_NoParameters(t *testing.T) {
	got := runSourceOutput(t, `import
    std::io
    std::tasks.Task
end

struct Point
    x: Int
    y: Int
end

fn apply_at(url: String, slow: Bool) -> String
    io.print("apply ${url}")
    if slow then "slow ${url}" else url
end

fn half(n: Int) -> Option<Int>
    if Int.remainder(n, 2) == 0 then Some(n / 2) else None
end

fn noisy(n: Int) -> Int
    io.print("noisy ${n}")
    n
end

fn twice(f: () -> String) -> String
    f() + f()
end

fn main()
    url = "a.org"
    slow = True
    later = &apply_at(url, slow)
    io.print("made")
    io.print(later())
    io.print(later())
    halved = &must half(noisy(4))
    sum = &(noisy(1) + 2)
    name = "Ada"
    hello = &"hello ${name}"
    point = &Point{x: noisy(5), y: 2}
    io.print("made the rest")
    io.inspect(halved())
    io.inspect(sum())
    io.print(hello())
    io.inspect(point())
    io.print(twice(&apply_at("b.org", False)))
    n =
        concurrent scope
            task = Task.spawn(scope, &noisy(42))
            Task.await(task)
        end
    io.inspect(n)
end
`)
	want := "made\napply a.org\nslow a.org\napply a.org\nslow a.org\nmade the rest\nnoisy 4\n2\nnoisy 1\n3\nhello Ada\nnoisy 5\nPoint{x: 5, y: 2}\napply b.org\napply b.org\nb.orgb.org\nnoisy 42\n42\n"
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}

// A `try` in a capture's body leaves the capture, as one in a lambda's body
// leaves the lambda: a failing one makes that call of the capture answer its
// Err or None, and the function around the capture goes on. This holds for
// a Result and an Option, a capture of no parameters passed where a generic
// `() -> Result<T, E>` is expected, and a partial capture's written
// argument.
func TestCaptureFunc_TryLeavesTheCapture(t *testing.T) {
	got := runSourceOutput(t, `import std::io

fn twice(n: Int) -> Result<Int, String>
    if n > 9 then Err("big") else Ok(n * 2)
end

fn half(n: Int) -> Option<Int>
    if Int.remainder(n, 2) == 0 then Some(n / 2) else None
end

fn load() -> Result<Int, String>
    Ok(3)
end

fn fail() -> Result<Int, String>
    Err("no")
end

fn add(a: Int, b: Int) -> Result<Int, String>
    if b > 9 then Err("big") else Ok(a + b)
end

fn attempt<T, E>(f: () -> Result<T, E>) -> Result<T, E>
    f()
end

fn go() -> Result<Int, String>
    io.inspect([1, 20] |> Iter.map(&Ok(try twice(&1) + 1)) |> Iter.to_list())
    io.print("go goes on")
    Ok(0)
end

fn main()
    io.inspect(go())
    io.inspect([2, 3] |> Iter.map(&Some(try half(&1) + 1)) |> Iter.to_list())
    io.inspect(attempt(&Ok(try load() + 1)))
    io.inspect(attempt(&Ok(try fail() + 1)))
    io.inspect([1, 20] |> Iter.map(&add(try load(), &1)) |> Iter.to_list())
end
`)
	want := "[Ok(3), Err(\"big\")]\ngo goes on\nOk(0)\n[Some(2), None]\nOk(4)\nErr(\"no\")\n[Ok(4), Err(\"big\")]\n"
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}
