package irbuild

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// A named function passed where a function value is expected runs, whatever
// spelling names it: a top-level fn, an owner-qualified impl fn, a
// selectively imported or file-qualified sibling, and through a pipe.
// `Iter.reduce` takes no function value (its seed is a lambda default), so a
// reduction calls the named function from a seeded lambda.
func TestNamedCallback_FunctionValuesRun(t *testing.T) {
	irBacklogProgramVM(t, map[string]string{
		"util.nomi": `pub fn plus(a: Int, b: Int) -> Int
  a + b
end

pub fn is_small(n: Int) -> Bool
  n < 3
end
`,
		"main_test.nomi": `import util
import util.{plus}

struct Money
  cents: Int
end

impl Money
  fn sum(a: Money, b: Money) -> Money
    Money{cents: a.cents + b.cents}
  end

  fn double(n: Int) -> Int
    n * 2
  end
end

fn add(a: Int, b: Int) -> Int
  a + b
end

fn longer(a: String, b: String) -> String
  if String.length(b) > String.length(a) then b else a
end

fn is_even(n: Int) -> Bool
  Int.remainder(n, 2) == 0
end

test "a top-level fn as a reduction"
  assert Iter.reduce([1, 2, 3], 0, fn acc, n -> add(acc, n)) == 6
  assert [1, 2, 3, 4] |> Iter.reduce(0, fn acc, n -> add(acc, n)) == 10
  assert Iter.reduce(["a", "ccc", "bb"], "", fn acc, s -> longer(acc, s)) == "ccc"
end

test "a top-level fn as an adapter"
  assert Iter.filter([1, 2, 3, 4], is_even) |> Iter.to_list() == [2, 4]
end

test "an imported fn"
  assert Iter.reduce([1, 2, 3], 0, fn acc, n -> plus(acc, n)) == 6
  assert Iter.reduce([1, 2, 3], 0, fn acc, n -> util.plus(acc, n)) == 6
  assert Iter.filter([1, 2, 3, 4], util.is_small) |> Iter.to_list() == [1, 2]
end

test "an owner-qualified impl fn"
  assert Iter.reduce([Money{cents: 1}, Money{cents: 2}], Money{cents: 0}, fn acc, m -> Money.sum(acc, m)).cents == 3
  assert Iter.map([1, 2], Money.double) |> Iter.to_list() == [2, 4]
end
`,
	}, "main_test.nomi", 4)
}

// A named function that uses `break` or `continue` (an iter-sensitive
// function) passed as the callback of the iteration operations that catch
// them. Its body is lowered in the signaling form its arity names: two
// parameters is a reduction's, one an adapter's or `Iter.each`'s. A
// reduction takes it as its callback with the starting value as `from:`, so
// its signals stop the reduction.
func TestNamedCallback_IterSensitiveFunctionsRun(t *testing.T) {
	const src = `import std::io

fn skip_odd(n: Int) -> Int
  if Int.remainder(n, 2) == 1 then
    continue
  end
  n * 10
end

fn keep_until_big(n: Int) -> Bool
  if n > 3 then
    break
  end
  Int.remainder(n, 2) == 0
end

fn below_five(n: Int) -> Bool
  if n >= 5 then
    break False
  end
  True
end

fn sum_small(total: Int, n: Int) -> Int
  if n < 0 then
    continue
  end
  if total > 10 then
    break total
  end
  total + n
end

fn stop_at_zero(total: Int, n: Int) -> Int
  if n == 0 then
    break
  end
  total + n
end

fn show_until_three(n: Int) -> Unit
  if n == 3 then
    break
  end
  io.print("each ${n}")
end

fn double_until(n: Int) -> Int
  if n > 20 then
    break
  end
  n * 2
end

test "map skips with continue"
  assert Iter.map([1, 2, 3, 4], skip_odd) |> Iter.to_list() == [20, 40]
  assert [1, 2, 3, 4] |> Iter.map(skip_odd) |> Iter.to_list() == [20, 40]
end

test "filter stops with a bare break"
  assert Iter.filter([1, 2, 3, 4, 5, 6], keep_until_big) |> Iter.to_list() == [2]
end

test "take_while stops with break False"
  assert Iter.take_while([1, 2, 7, 3], below_five) |> Iter.to_list() == [1, 2]
end

test "reduce continues and breaks with the accumulator"
  assert Iter.reduce([1, -5, 2, 3, 20, 4], 0, sum_small) == 26
  assert Iter.reduce([1, 2, 0, 4], 0, stop_at_zero) == 3
end

test "each stops"
  Iter.each([1, 2, 3, 4], show_until_three)
  assert True
end

test "iterate stops"
  assert Iter.iterate(1, double_until) |> Iter.to_list() == [1, 2, 4, 8, 16]
end
`
	out := irTestBodyVM(t, src, 6)
	if !strings.Contains(out, ":: each stops\n  each 1\n  each 2\n") || strings.Contains(out, "each 3") {
		t.Errorf("Iter.each did not stop at the named callback's break:\n%s", out)
	}
}

// An iter-sensitive function in parentheses is the callback itself, as the
// checker admits it and `nomi fmt` writes it without them.
func TestNamedCallback_ParenthesizedIterSensitiveFunctionsRun(t *testing.T) {
	const src = `fn skip_big(n: Int) -> Int
  if n > 100 then
    continue
  end
  n
end

fn stop_at_zero(total: Int, n: Int) -> Int
  if n == 0 then
    break
  end
  total + n
end

test "map skips through parentheses"
  assert [5, 500, 7] |> Iter.map((skip_big)) |> Iter.to_list() == [5, 7]
  assert Iter.map([5, 500, 7], f: ((skip_big))) |> Iter.to_list() == [5, 7]
end

test "reduce stops through parentheses"
  assert [1, 2, 0, 4] |> Iter.reduce(0, (stop_at_zero)) == 3
  assert Iter.reduce([1, 2, 0, 4], 0, (stop_at_zero)) == 3
end
`
	irTestBodyVM(t, src, 2)
}

// `random.Generator.bool()` names a std module's type whose member is
// instantiated per program; it lowers as `Generator.bool()` does.
func TestNamedCallback_StdModuleTypeQualifiedGenericMember(t *testing.T) {
	const src = `import std::random
import std::random.{Generator, Seed}

test "the module-qualified spelling"
  seed = random.Seed.from_int(7)
  (a, _) = random.Generator.step(random.Generator.bool(), seed)
  (b, _) = Generator.step(Generator.bool(), Seed.from_int(7))
  assert a == b
  (n, _) = random.Generator.step(random.Generator.constant(3), seed)
  assert n == 3
end
`
	irTestBodyVM(t, src, 1)
}

// A std type imported under an alias is that type as an owner qualifier.
func TestNamedCallback_StdOwnerImportedUnderAnAlias(t *testing.T) {
	const src = `import std::iter.Iter as It
import std::strings.String as Str

test "aliased owners"
  assert It.count([1, 2]) == 2
  assert It.map([1, 2], fn x -> x + 1) |> It.to_list() == [2, 3]
  assert Str.length("abc") == 3
end
`
	irTestBodyVM(t, src, 1)
}

// `derive FromJson` decodes an `Option<T>` field with std/json's
// `decode_field<Option<T>>`, a call whose type argument is an applied
// generic type.
func TestNamedCallback_DeriveFromJsonOptionField(t *testing.T) {
	const src = `import std::json.{Json, FromJson}

struct User
  name: String
  age: Option<Int>
  nick: Option<String>
end

derive FromJson for User

fn decode(src: String) -> Result<User, String>
  case Json.decode(src)
    Ok(j) -> Result.map_err(User.from_json(j), fn e -> Json.ShapeError.to_string(e))
    Err(_) -> Err("bad json")
  end
end

test "present, absent and mistyped optional fields"
  assert Ok(a) = decode("{\"name\": \"a\", \"age\": 3}")
  assert a.age == Some(3)
  assert a.nick == None
  assert Ok(b) = decode("{\"name\": \"b\", \"nick\": \"bee\"}")
  assert b.nick == Some("bee")
  assert decode("{\"name\": \"c\", \"age\": \"old\"}") == Err("age: expected Int, got string")
end
`
	irTestBodyVM(t, src, 1)
}

// A program's own `Date` beside std/calendar's: an owner-qualified call that
// omits a default, or names an argument past an omitted one, inside an
// assertion subject is the program's `Date.new`, never std's.
func TestNamedCallback_LocalOwnerSharingAStdNameWithDefaults(t *testing.T) {
	const src = `struct Date
  year: Int
  month: Int
  day: Int
end

impl Date
  fn new(year: Int, month: Int = 1, day: Int = 1) -> Date
    Date{year:, month:, day:}
  end

  fn is_same(a: Date, b: Date, strict: Bool = True) -> Bool
    a.year == b.year and (not strict or a.day == b.day)
  end
end

test "an omitted default in an assertion subject"
  assert Date.new(2026).month == 1
end

test "a named argument past an omitted default"
  assert Date.new(2026, day: 5).day == 5
  assert Date.new(2026, day: 5).month == 1
end

test "a failing named call reports the written arguments"
  y = 2026
  d = 4
  assert Date.is_same(Date.new(y, day: d), Date.new(y), strict: True)
end
`
	out := irTestBodyVM(t, src, 3)
	if !strings.Contains(out, "Date.new(y, day: d)\n        = Date{day: 4, month: 1, year: 2026}") {
		t.Errorf("the failing case does not report the named call's value:\n%s", out)
	}
}

// A named argument that leaves a std function's trailing defaults out is a
// std short call inside an assertion subject too, as it is outside one: its
// positional form goes through the whole call dispatch. `String.pad_start`
// with `width:` named and `fill` left out was BLOCKED there.
func TestNamedCallback_StdShortCallWithANamedArgumentInAnAssertion(t *testing.T) {
	const src = `test "a named argument before an omitted trailing default"
  assert String.pad_start("7", width: 3) == "  7"
end

test "a failing one reports the written arguments"
  w = 3
  assert String.pad_start("7", width: w) == "7"
end
`
	out := irTestBodyVM(t, src, 2)
	if !strings.Contains(out, "String.pad_start(\"7\", width: w)\n        = \"  7\"") {
		t.Errorf("the failing case does not report the named call's value:\n%s", out)
	}
}

// A named argument past a std parameter left to its default (`width:` past
// `style` in String.join_list) leaves a hole the default fills. Inside an
// assertion subject it lowers as it does outside one; it was BLOCKED there
// as "a named argument".
func TestNamedCallback_StdShortCallWithAHoleInAnAssertion(t *testing.T) {
	const src = `import
    std::strings.ListWidth
end

test "a named argument past an omitted default"
  assert String.join_list(["a", "b"], Locale"en", width: .Short) == "a & b"
end

test "a failing one still reports the call's value"
  w = ListWidth.Short
  assert String.join_list(["a", "b"], Locale"en", width: w) == "a and b"
end
`
	out := irTestBodyVM(t, src, 2)
	if !strings.Contains(out, "= \"a & b\"") {
		t.Errorf("the failing case does not report the named call's value:\n%s", out)
	}
}

// A non-scalar `${x}` hole in a std body renders as it does in user code, so
// the body is retained. This isolates the std-side gate with a structural
// value, which needs no impl lookup in the one-module std this harness builds.
func TestNamedCallback_StdBodyInterpolatesAStructuralValue(t *testing.T) {
	const body = "pub fn label(pair: (Int, String)) -> String\n  \"pair ${pair}\"\nend\n"
	var c irFuncRetentionCount
	defer c.observe(t, irFromStd)()
	lowerStdSourceOnly(t, body)
	if !slicesContain(c.retained, "irstdcall.label") {
		t.Fatalf("a std body interpolating a tuple was not retained: retained %v, walked %v",
			c.retained, c.walked)
	}
}

// irDeclinesOf lowers src as a one-file program and answers the first decline
// reason of each body the builder declined. The front end must accept src.
func irDeclinesOf(t *testing.T, src string) map[string]string {
	t.Helper()
	path := filepath.Join(t.TempDir(), "main.nomi")
	if err := os.WriteFile(path, []byte(src), 0600); err != nil {
		t.Fatal(err)
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatalf("the front end rejects this, so the decline is not what is tested: %v", err)
	}
	declined := map[string]string{}
	p.Declines.Observed = func(fn, reason string) { declined[fn] = reason }
	if _, _, err := GenerateIR(p); err != nil {
		t.Fatal(err)
	}
	return declined
}

// A named argument past a generic std function's parameter left to its
// default: `key:` past `direction: Direction = Direction.Ascending` of
// `Iter.sort_by`. The shared lowering builds no accessor for a generic
// function's default, and the default names `Direction`, which the calling
// file does not import, so the program builds the accessor in std/iter's
// scope (stdInstances.defaultAccessor). It was an internal compiler error,
// "a function value with no reference record", from lowering the default
// in the caller's file. The file's own `Direction` shows the default is
// std's: std's `.Ascending` sorts ascending.
func TestNamedCallback_GenericStdDefaultSkippedByName(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
enum Direction
  Descending
  Ascending
end
struct P
  name: String
  age: Int
end
fn by_size<T>(xs: List<T>, f: (T) -> Int) -> List<T>
  Iter.sort_by(xs, key: f)
end
fn noisy(s: String) -> Int
  io.print("key ${s}")
  String.length(s)
end
fn main()
  io.print("${Iter.sort_by(["bb", "a", "ccc"], key: String.length)}")
  io.print("${Iter.sort_by(["bb", "a", "ccc"], key: fn s -> String.length(s))}")
  io.print("${["bb", "a", "ccc"] |> Iter.sort_by(key: String.length)}")
  io.print("${Iter.sort_by(["bb", "a", "ccc"], direction: .Descending, key: String.length)}")
  io.print("${Iter.sort_by(1..=3, key: fn n -> 0 - n)}")
  io.inspect(Iter.sort_by([P{name: "a", age: 3}, P{name: "b", age: 1}], key: .age))
  io.print("${Iter.sort_by({"x" => 2, "y" => 1}, key: fn (_, v) -> v)}")
  io.print("${["ccc", "a", "bb"] |> Iter.map(fn s -> "${s}!") |> Iter.sort_by(key: String.length)}")
  io.print("${by_size([[1, 2], [3]], fn l -> Iter.count(l))}")
  io.print("${by_size(["zz", "y"], String.length)}")
  io.print("${Iter.sort_by(["bb", "a"], key: noisy)}")
  sort = &Iter.sort_by(&1, key: String.length)
  io.print("${sort(["bb", "a"])}")
  io.inspect(Direction.Descending)
end
`, `[a, bb, ccc]
[a, bb, ccc]
[a, bb, ccc]
[ccc, bb, a]
[3, 2, 1]
[P{name: "b", age: 1}, P{name: "a", age: 3}]
[(y, 1), (x, 2)]
[a!!, bb!!, ccc!!]
[[3], [1, 2]]
[y, zz]
key a
key bb
[a, bb]
[a, bb]
Descending
`)
}

// The same call inside an assertion subject, whose failing case reports
// the call's value.
func TestNamedCallback_GenericStdDefaultSkippedByNameInAnAssertion(t *testing.T) {
	const src = `test "a named argument past a generic function's omitted default"
  assert Iter.sort_by(["bb", "a", "ccc"], key: String.length) == ["a", "bb", "ccc"]
  assert (["bb", "a", "ccc"] |> Iter.sort_by(key: String.length)) == ["a", "bb", "ccc"]
end

test "a failing one reports the call's value"
  assert Iter.sort_by(["bb", "a"], key: String.length) == ["bb", "a"]
end
`
	out := irTestBodyVM(t, src, 2)
	if !strings.Contains(out, "= [\"a\", \"bb\"]") {
		t.Errorf("the failing case does not report the named call's value:\n%s", out)
	}
}
