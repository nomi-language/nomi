package vmhost

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/irbuild"
)

// Subtypes at load and at run time (subtypes.go): a literal is
// checked against each rule of its chain before anything runs, a rule with
// effects is an error at its declaration, and `option_from` checks a value
// when the program runs.

const subtypeChecksSrc = `import
    std::duration.{Duration, NonNegativeDuration, PositiveDuration}
    std::io
end

subtype Probability NonNegativeFloat
    when fn p -> p <= 1.0
end

subtype Port Int
    when fn port -> port >= 1 and port <= 65535
end

subtype Capped Float
    when fn x -> x < 0.9
end

subtype Half Probability and Capped
    when fn p -> p <= 0.5
end

struct Span
    low:  Int
    high: Int
    when fn span -> span.low <= span.high
end

subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end

subtype Weights Map<String, Float>
    when fn m -> Map.size(m) > 0
end

subtype Many<T> List<T>
    when fn xs -> not Iter.empty?(xs)
end

subtype Ascending<T> List<T> where T: Comparable
    when fn xs -> Iter.zip(xs, Iter.drop(xs, 1)) |> Iter.all_match?(fn (a, b) -> a <= b)
end

subtype Run<T> Many<T> and Ascending<T> where T: Comparable
    when fn xs -> List.length(xs) <= 3
end

fn interval(d: PositiveDuration) -> Duration
    d
end

fn wait(d: NonNegativeDuration) -> Duration
    d
end

fn chance(p: Probability) -> Float
    p * 100.0
end

fn per_slot(total: Int, slots: PositiveInt) -> Int
    total / slots
end

subtype Wide Range<Int>
    when fn r -> Range.contains?(r, 0) and Range.contains?(r, 5)
end

fn span(r: Wide) -> Int
    Iter.count(r)
end

`

func TestSubtype_LiteralsAreCheckedWhenTheProgramIsCompiled(t *testing.T) {
	for _, tc := range []struct{ body, want string }{
		{"    p: Port = 0\n    io.inspect(p)\n",
			"0 is not a Port: `fn port -> port >= 1 and port <= 65535` is false"},
		{"    io.inspect(chance(1.5))\n",
			"1.5 is not a Probability: `fn p -> p <= 1.0` is false"},
		{"    io.inspect(chance(-0.5))\n",
			"-0.5 is not a Probability: Probability is a subtype of NonNegativeFloat, and NonNegativeFloat's rule `fn x -> x >= 0.0` is false"},
		{"    n: PositiveInt = -3\n    io.inspect(n)\n",
			"-3 is not a PositiveInt: PositiveInt is a subtype of NonNegativeInt, and NonNegativeInt's rule `fn n -> n >= 0` is false"},
		{"    h: Half = -0.1\n    io.inspect(h)\n",
			"-0.1 is not a Half: Half is a subtype of Probability, which is a subtype of NonNegativeFloat, and NonNegativeFloat's rule `fn x -> x >= 0.0` is false"},
		{"    h: Half = 0.95\n    io.inspect(h)\n",
			"0.95 is not a Half: Half is a subtype of Capped, and Capped's rule `fn x -> x < 0.9` is false"},
		{"    h: Half = 0.7\n    io.inspect(h)\n",
			"0.7 is not a Half: `fn p -> p <= 0.5` is false"},
		{"    d: NonZeroDecimal = 0.00d\n    io.inspect(d)\n",
			"0.00d is not a NonZeroDecimal: `fn d -> d != 0d` is false"},
		{"    d: PositiveDecimal = -1.5d\n    io.inspect(d)\n",
			"-1.5d is not a PositiveDecimal: PositiveDecimal is a subtype of NonNegativeDecimal, and NonNegativeDecimal's rule `fn d -> d >= 0d` is false"},
		{"    s: NonEmptyString = \"\"\n    io.inspect(s)\n",
			"\"\" is not a NonEmptyString: `fn s -> s != \"\"` is false"},
		{"    t: PositiveDuration = Duration\"0s\"\n    io.inspect(t)\n",
			"Duration\"0s\" is not a PositiveDuration: PositiveDuration is a subtype of NonZeroDuration, and NonZeroDuration's rule `fn d -> Duration.as_nanos(d) != 0` is false"},
		{"    io.inspect(wait(Duration\"-1s\"))\n",
			"Duration\"-1s\" is not a NonNegativeDuration: `fn d -> Duration.as_nanos(d) >= 0` is false"},
		{"    io.inspect(String.repeat(\"ab\", -2))\n",
			"-2 is not a NonNegativeInt: `fn n -> n >= 0` is false"},
		{"    io.inspect(span(1..3))\n",
			"this Wide literal breaks its rule: `fn r -> Range.contains?(r, 0) and Range.contains?(r, 5)` is false"},
		{"    io.inspect(Iter.chunks([1, 2], 0) |> Iter.to_list())\n",
			"0 is not a PositiveInt: PositiveInt is a subtype of NonZeroInt, and NonZeroInt's rule `fn n -> n != 0` is false"},
		{"    io.inspect(Int.pow(2, -1))\n",
			"-1 is not a NonNegativeInt: `fn n -> n >= 0` is false"},
		{"    io.inspect(Port(70000))\n",
			"70000 is not a Port: `fn port -> port >= 1 and port <= 65535` is false"},
		{"    io.inspect(Span{low: 5, high: 1})\n",
			"this Span literal breaks its rule: `fn span -> span.low <= span.high` is false"},
		{"    io.inspect(Float.equal_within?(1.0, 1.0, -1.0))\n",
			"-1.0 is not a NonNegativeFloat: `fn x -> x >= 0.0` is false"},
		{"    p: Pair = [1, 2, 3]\n    io.inspect(p)\n",
			"this Pair literal breaks its rule: `fn xs -> List.length(xs) == 2` is false"},
		{"    ps: List<Pair> = [[1, 2], [3]]\n    io.inspect(ps)\n",
			"this Pair literal breaks its rule: `fn xs -> List.length(xs) == 2` is false"},
		{"    w: Option<Weights> = Some({})\n    io.inspect(w)\n",
			"this Weights literal breaks its rule: `fn m -> Map.size(m) > 0` is false"},
		{"    m: Many<String> = []\n    io.inspect(m)\n",
			"this Many<String> literal breaks its rule: `fn xs -> not Iter.empty?(xs)` is false"},
		{"    a: Ascending<Int> = [2, 1]\n    io.inspect(a)\n",
			"this Ascending<Int> literal breaks its rule: `fn xs -> Iter.zip(xs, Iter.drop(xs, 1)) |> Iter.all_match?(fn (a, b) -> a <= b)` is false"},
		{"    r: Run<Int> = [3, 1]\n    io.inspect(r)\n",
			"this Run<Int> literal breaks the rule of Ascending<Int>, a supertype of it: `fn xs -> Iter.zip(xs, Iter.drop(xs, 1)) |> Iter.all_match?(fn (a, b) -> a <= b)` is false"},
		{"    r: Run<Int> = [1, 2, 3, 4]\n    io.inspect(r)\n",
			"this Run<Int> literal breaks its rule: `fn xs -> List.length(xs) <= 3` is false"},
		{"    ms: List<Many<PositiveInt>> = [[1], [0]]\n    io.inspect(ms)\n",
			"0 is not a PositiveInt: PositiveInt is a subtype of NonZeroInt, and NonZeroInt's rule `fn n -> n != 0` is false"},
		{"    c = Port.option_from(1) == None\n    n: NonNegativeInt = if c then 1 else -1\n    io.inspect(n)\n",
			"-1 is not a NonNegativeInt: `fn n -> n >= 0` is false"},
	} {
		ds := literalDiagnostics(t, subtypeChecksSrc+"fn main()\n"+tc.body+"end\n")
		if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
			t.Errorf("%s: diagnostics = %v, want one reading %q", strings.TrimSpace(tc.body), ds, tc.want)
		}
	}
}

// The prelude's range subtypes check a range literal's bounds against each
// other when the program is compiled: their rules read the range's parts
// (Range.start, Range.stop, Range.inclusive?), which lower for any
// Comparable element, so clamp's ClosedRange and random's BoundedRange are
// checked at every element type they take.
func TestSubtype_RangeSubtypesCheckBoundsThatMustAgree(t *testing.T) {
	nonEmpty := func(elem string) string {
		return "breaks the rule of NonEmptyRange<" + elem + ">, a supertype of it: `fn r -> Range.contains?(r, Range.start(r))` is false"
	}
	for _, tc := range []struct{ src, want string }{
		{"fn main()\n    dbg Int.clamp(5, 10..=1)\nend\n",
			"this ClosedRange<Int> literal " + nonEmpty("Int")},
		{"fn main()\n    dbg Comparable.clamp(5, 10..=1)\nend\n",
			"this ClosedRange<Int> literal " + nonEmpty("Int")},
		{"fn main()\n    dbg String.clamp(\"b\", \"z\"..=\"a\")\nend\n",
			"this ClosedRange<String> literal " + nonEmpty("String")},
		{"fn main()\n    dbg Float.clamp(0.5, 0.0..1.0)\nend\n",
			"this ClosedRange<Float> literal breaks its rule: `fn r -> Range.inclusive?(r) or not Range.bounded?(r)` is false"},
		{"import std::random.Generator\n\nfn main()\n    _ = Generator.int(6..=1)\nend\n",
			"this BoundedRange<Int> literal " + nonEmpty("Int")},
		{"import std::random.Generator\n\nfn main()\n    _ = Generator.int(4..4)\nend\n",
			"this BoundedRange<Int> literal " + nonEmpty("Int")},
		{"import std::random.Generator\n\nfn main()\n    _ = Generator.float(2.5..1.5)\nend\n",
			"this FiniteRange literal " + nonEmpty("Float")},
		{"fn main()\n    r: NonEmptyRange<Int> = 3..3\n    dbg r\nend\n",
			"this NonEmptyRange<Int> literal breaks its rule: `fn r -> Range.contains?(r, Range.start(r))` is false"},
	} {
		ds := literalDiagnostics(t, tc.src)
		if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
			t.Errorf("diagnostics = %v, want one reading %q\n%s", ds, tc.want, tc.src)
		}
	}
}

// A range's parts read the same for every element type, a range computed
// when the program runs goes through option_from, and clamp and random take
// the range subtypes: an unbounded range clamps only below, and a range
// with a NaN end is no ClosedRange.
func TestSubtype_RangeSubtypesRunOverTheirParts(t *testing.T) {
	p, err := LoadSource("main", `import
    std::io
    std::random.{Generator, Seed}
end

struct Version
    major: Int
end

derive Comparable for Version

fn main()
    io.inspect((Range.start(2..5), Range.stop(2..5), Range.inclusive?(2..5)))
    io.inspect((Range.start("a"..="c"), Range.stop(Range.from(4)), Range.inclusive?(Range.from(4))))
    v1 = Version{major: 1}
    v3 = Version{major: 3}
    io.inspect(Range.stop(v1..=v3))
    io.inspect(Version.clamp(Version{major: 9}, must ClosedRange.option_from(v1..=v3)))
    io.inspect(ClosedRange.option_from(v3..=v1))
    io.inspect((Int.clamp(-4, Range.from(0)), Int.clamp(40, Range.from(0)), Int.clamp(40, 0..=11)))
    io.inspect(ClosedRange.option_from(0.0..=Float.nan()))
    io.inspect(BoundedRange.option_from(0.0..1.0))
    io.inspect(BoundedRange.option_from(Range.from(1)))
    n = 3
    io.inspect(BoundedRange.option_from(n..n))
    (x, _) = Generator.step(Generator.int(must BoundedRange.option_from(n..=n)), Seed.from_int(1))
    io.inspect(x)
    io.inspect(Iter.map([1..=2, 5..9], Range.start) |> Iter.to_list())
end
`)
	if err != nil {
		t.Fatal(err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	const want = "(2, Some(5), False)\n(\"a\", None, False)\nSome(Version{major: 3})\nVersion{major: 3}\nNone\n(0, 40, 11)\nNone\nSome(0.0..1.0)\nNone\nNone\n3\n[1, 5]\n"
	if out.String() != want {
		t.Errorf("output = %q, want %q", out.String(), want)
	}
}

// A subtype a listed std module declares (std::process's ExitCode) is lowered
// with the listed modules, which name its `option_from` by its impl block, as a
// program's own are (irbuild's implFuncLink): its literals are checked as a
// shared module's are, in a field and an argument alike.
func TestSubtype_AListedStdModulesSubtypeChecksItsLiterals(t *testing.T) {
	for _, tc := range []struct{ src, want string }{
		{"import std::process.Exit\n\nfn main() -> Result<Unit, Exit>\n    Err(Exit{code: 300})\nend\n",
			"300 is not an ExitCode: `fn code -> code >= 0 and code <= 255` is false"},
		{"import std::process.ExitCode\n\nfn main()\n    c: ExitCode = -1\n    dbg c\nend\n",
			"-1 is not an ExitCode: `fn code -> code >= 0 and code <= 255` is false"},
		{"import std::tasks.Task\n\nfn main()\n    xs = [1] |> Task.map(fn x -> x * 2, max_running: 0) |> Iter.to_list()\n    dbg xs\nend\n",
			"0 is not a PositiveInt: PositiveInt is a subtype of NonZeroInt, and NonZeroInt's rule `fn n -> n != 0` is false"},
	} {
		ds := literalDiagnostics(t, tc.src)
		if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
			t.Errorf("diagnostics = %v, want one reading %q\n%s", ds, tc.want, tc.src)
		}
	}
	if _, err := LoadSource("main", "import std::process.Exit\n\nfn main() -> Result<Unit, Exit>\n    Err(Exit{code: 255})\nend\n"); err != nil {
		t.Errorf("Exit{code: 255} does not load: %v", err)
	}
}

// A literal of a generic subtype another file declares is checked through
// that declaration's `option_from`, whatever the literal's file names: a file
// that imports only a function taking the subtype checks its literal
// arguments, an import of the subtype's name alone for them is unused, and
// a file declaring its own type of the same name still checks against the
// other file's rule.
func TestSubtype_AGenericSubtypesLiteralNeedsNoNameInScope(t *testing.T) {
	const lib = "pub subtype Many<T> List<T>\n" +
		"    when fn xs -> List.length(xs) > 1\n" +
		"end\n" +
		"\n" +
		"pub subtype Asc<T> List<T> where T: Comparable\n" +
		"    when fn xs -> Iter.zip(xs, Iter.drop(xs, 1)) |> Iter.all_match?(fn (a, b) -> a <= b)\n" +
		"end\n" +
		"\n" +
		"pub fn first(xs: Many<Int>) -> Int\n" +
		"    must Iter.first(xs)\n" +
		"end\n" +
		"\n" +
		"pub fn top<T>(xs: Asc<T>) -> Option<T> where T: Comparable\n" +
		"    Iter.last(xs)\n" +
		"end\n"
	got := runProject(t, map[string]string{"lib.nomi": lib, "main.nomi": "import\n    std::io\n    lib.{first, top}\nend\n\n" +
		"fn main()\n    io.inspect(first([1, 2]))\n    io.inspect(top([1, 3]))\nend\n"})
	if want := "1\nSome(3)\n"; got != want {
		t.Errorf("output = %q, want %q", got, want)
	}
	for _, tc := range []struct{ name, main, want string }{
		{"a broken rule", "import lib.first\n\nfn main()\n    dbg first([1])\nend\n",
			"this Many<Int> literal breaks its rule: `fn xs -> List.length(xs) > 1` is false"},
		{"a bounded rule", "import lib.top\n\nfn main()\n    dbg top([3, 1])\nend\n",
			"this Asc<Int> literal breaks its rule: `fn xs -> Iter.zip(xs, Iter.drop(xs, 1)) |> Iter.all_match?(fn (a, b) -> a <= b)` is false"},
		{"a name of its own", "import lib.first\n" +
			"\n" +
			"subtype Many<T> List<T>\n" +
			"    when fn xs -> List.length(xs) > 5\n" +
			"end\n" +
			"\n" +
			"fn main()\n" +
			"    m: Many<Int> = [1, 2, 3, 4, 5, 6]\n" +
			"    dbg m\n" +
			"    dbg first([1])\n" +
			"end\n",
			"this Many<Int> literal breaks its rule: `fn xs -> List.length(xs) > 1` is false"},
		{"an import used by nothing", "import lib.{Many, first}\n\nfn main()\n    dbg first([1, 2])\nend\n",
			"imported name 'Many' is unused — remove it from the import"},
		{"a broken bound", "import lib.Asc\n\nstruct Circle\n    r: Int\nend\n\nfn main()\n    u: Asc<Circle> = []\n    dbg u\nend\n",
			"Circle does not implement Comparable (required by `where T: Comparable`)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": tc.main} {
				if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
					t.Fatal(err)
				}
			}
			_, err := Load(filepath.Join(dir, "main.nomi"))
			if err == nil {
				t.Fatalf("the program loads; want %q", tc.want)
			}
			if !strings.Contains(err.Error(), tc.want) {
				t.Errorf("load error = %v, want one reading %q", err, tc.want)
			}
		})
	}
}

// A literal of another file's type is checked by that type's own rule in a
// file that declares a type of the same name with another rule: a generic
// subtype passed to a function, named through an alias, or written in a
// test block, and a validated type, generic or not, built through an
// alias. Each main file's own type has a rule the literal breaks where the
// other file's holds, or holds where the other file's breaks, so a check
// run through the local type's `option_from` fails the case.
func TestSubtype_ALiteralKeepsItsTypesRuleBesideALocalTypeOfItsName(t *testing.T) {
	const many = "pub subtype Many<T> List<T>\n" +
		"    when fn xs -> List.length(xs) > 1\n" +
		"end\n" +
		"\n" +
		"pub fn first(xs: Many<Int>) -> Int\n" +
		"    must Iter.first(xs)\n" +
		"end\n"
	const code = "pub type Code Int\n    when fn n -> n > 1\nend\n\npub fn f(c: Code) -> Code\n    c\nend\n"
	const pair = "pub type Pair<T> List<T>\n" +
		"    when fn xs -> List.length(xs) == 2\n" +
		"end\n" +
		"\n" +
		"pub fn f(p: Pair<Int>) -> Pair<Int>\n" +
		"    p\n" +
		"end\n"
	for _, tc := range []struct{ name, lib, main, out, err string }{
		{"a generic subtype", many,
			"import lib.first\n" +
				"\n" +
				"subtype Many<T> List<T>\n" +
				"    when fn xs -> List.length(xs) > 5\n" +
				"end\n" +
				"\n" +
				"fn main()\n" +
				"    m: Many<Int> = [1, 2, 3, 4, 5, 6]\n" +
				"    dbg m\n" +
				"    dbg first([1, 2])\n" +
				"end\n",
			"dbg line 9: m = [1, 2, 3, 4, 5, 6]\ndbg line 10: first([1, 2]) = 1\n", ""},
		{"a generic subtype it breaks", many,
			"import lib.first\n\nsubtype Many<T> List<T>\n    when fn xs -> List.length(xs) > 0\nend\n\nfn main()\n    dbg first([1])\nend\n",
			"", "this Many<Int> literal breaks its rule: `fn xs -> List.length(xs) > 1` is false"},
		{"a generic subtype under an alias", many,
			"import lib.Many as M\n" +
				"\n" +
				"subtype Many<T> List<T>\n" +
				"    when fn xs -> List.length(xs) > 5\n" +
				"end\n" +
				"\n" +
				"fn main()\n" +
				"    k: M<Int> = [1, 2]\n" +
				"    dbg k\n" +
				"end\n",
			"dbg line 9: k = [1, 2]\n", ""},
		{"a generic subtype under an alias it breaks", many,
			"import lib.Many as M\n" +
				"\n" +
				"subtype Many<T> List<T>\n" +
				"    when fn xs -> List.length(xs) > 0\n" +
				"end\n" +
				"\n" +
				"fn main()\n" +
				"    k: M<Int> = [1]\n" +
				"    dbg k\n" +
				"end\n",
			"", "this Many<Int> literal breaks its rule: `fn xs -> List.length(xs) > 1` is false"},
		{"a generic subtype in a test", many,
			"import lib.first\n" +
				"\n" +
				"subtype Many<T> List<T>\n" +
				"    when fn xs -> List.length(xs) > 0\n" +
				"end\n" +
				"\n" +
				"test \"first\"\n" +
				"    assert first([1]) == 1\n" +
				"end\n",
			"", "this Many<Int> literal breaks its rule: `fn xs -> List.length(xs) > 1` is false"},
		{"a validated type", code,
			"import lib.{Code as C, f}\n\ntype Code Int\n    when fn n -> n > 5\nend\n\nfn main()\n    dbg f(C(2))\nend\n",
			"dbg line 8: f(C(2)) = Code(2)\n", ""},
		{"a validated type it breaks", code,
			"import lib.{Code as C, f}\n\ntype Code Int\n    when fn n -> n > 0\nend\n\nfn main()\n    dbg f(C(1))\nend\n",
			"", "1 is not a Code: `fn n -> n > 1` is false"},
		{"a generic validated type", pair,
			"import lib.{Pair as P, f}\n" +
				"\n" +
				"type Pair<T> List<T>\n" +
				"    when fn xs -> List.length(xs) == 3\n" +
				"end\n" +
				"\n" +
				"fn main()\n" +
				"    q: P<Int> = P([1, 2])\n" +
				"    dbg f(q)\n" +
				"end\n",
			"dbg line 9: f(q) = Pair([1, 2])\n", ""},
		{"a generic validated type it breaks", pair,
			"import lib.{Pair as P, f}\n" +
				"\n" +
				"type Pair<T> List<T>\n" +
				"    when fn xs -> List.length(xs) > 0\n" +
				"end\n" +
				"\n" +
				"fn main()\n" +
				"    q: P<Int> = P([1])\n" +
				"    dbg f(q)\n" +
				"end\n",
			"", "this Pair<Int> literal breaks its rule: `fn xs -> List.length(xs) == 2` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"lib.nomi": tc.lib, "main.nomi": tc.main}
			if tc.err == "" {
				if got := runProject(t, files); got != tc.out {
					t.Errorf("output = %q, want %q", got, tc.out)
				}
				return
			}
			dir := t.TempDir()
			for name, src := range files {
				if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
					t.Fatal(err)
				}
			}
			_, err := Load(filepath.Join(dir, "main.nomi"))
			if err == nil {
				t.Fatalf("the program loads; want %q", tc.err)
			}
			if !strings.Contains(err.Error(), tc.err) {
				t.Errorf("load error = %v, want one reading %q", err, tc.err)
			}
		})
	}
}

func TestSubtype_ARuleThatCannotBeEvaluated(t *testing.T) {
	const decls = "import std::io\n" +
		"\n" +
		"fn loud?(n: Int) -> Bool\n" +
		"    io.print(\"checking\")\n" +
		"    n > 0\n" +
		"end\n" +
		"\n" +
		"fn spin?(n: Int) -> Bool\n" +
		"    if n > 100000000 then True else spin?(n + 1)\n" +
		"end\n" +
		"\n" +
		"subtype Noisy Int\n" +
		"    when loud?\n" +
		"end\n" +
		"subtype Slow Int\n" +
		"    when spin?\n" +
		"end\n" +
		"subtype Trapping Int\n" +
		"    when fn n -> 10 / must NonZeroInt.option_from(n) > 1\n" +
		"end\n" +
		"subtype Padded String\n" +
		"    when fn s -> String.length(String.repeat(s, 2)) < 10\n" +
		"end\n" +
		"\n"
	for _, tc := range []struct{ body, want string }{
		{"    io.inspect(Noisy.option_from(1))\n",
			"the rule of Noisy has effects (loud? calls io.print): a rule is a pure function of the value it checks"},
		{"    p: Padded = \"ab\"\n    io.inspect(p)\n",
			"the rule of Padded calls a function whose cost grows with its argument (lambda calls strings.String.repeat): a rule must be bounded"},
		{"    s: Slow = 1\n    io.inspect(s)\n",
			"1 cannot be checked as a Slow when the program is compiled: its rule `spin?` did not finish within 1000000 steps"},
		{"    t: Trapping = 0\n    io.inspect(t)\n",
			"0 is not a Trapping: Trapping's rule `fn n -> 10 / must NonZeroInt.option_from(n) > 1` failed: "},
	} {
		ds := literalDiagnostics(t, decls+"fn main()\n"+tc.body+"end\n")
		found := false
		for _, d := range ds {
			if strings.HasPrefix(d.Message, tc.want) {
				found = true
			}
		}
		if !found {
			t.Errorf("%s: diagnostics = %v, want one reading %q", strings.TrimSpace(tc.body), ds, tc.want)
		}
	}
}

// A generic subtype's rule is checked for effects at its declaration,
// as a non-generic one's is, whether or not any literal of it is checked
// or its `option_from` called: each is reported once, at its `when`, and a
// literal of it is not reported again. A pure one is no error.
func TestSubtype_AGenericRuleWithEffectsIsAnErrorAtItsDeclaration(t *testing.T) {
	const src = "import std::io\n" +
		"\n" +
		"subtype Loud<T> List<T>\n" +
		"    when fn xs ->\n" +
		"        io.print(\"checking\")\n" +
		"        not Iter.empty?(xs)\n" +
		"    end\n" +
		"end\n" +
		"\n" +
		"subtype Sorted<T> List<T> where T: Comparable\n" +
		"    when fn xs ->\n" +
		"        io.print(\"sorting\")\n" +
		"        Iter.zip(xs, Iter.drop(xs, 1)) |> Iter.all_match?(fn (a, b) -> a <= b)\n" +
		"    end\n" +
		"end\n" +
		"\n" +
		"subtype Filled<K, V> Map<K, V>\n" +
		"    when fn m ->\n" +
		"        io.print(\"filling\")\n" +
		"        Map.size(m) > 0\n" +
		"    end\n" +
		"end\n" +
		"\n" +
		"subtype Quiet<T> List<T>\n" +
		"    when fn xs -> not Iter.empty?(xs)\n" +
		"end\n" +
		"\n" +
		"subtype Over<T> Quiet<T>\n" +
		"    when fn xs ->\n" +
		"        io.print(\"over\")\n" +
		"        List.length(xs) > 1\n" +
		"    end\n" +
		"end\n" +
		"\n"
	for _, tc := range []struct{ name, body string }{
		{"no literal or call", "    io.print(\"hi\")\n"},
		{"a literal of each", "    a: Loud<Int> = [1]\n    b: Over<Int> = [1, 2]\n    io.inspect((a, b))\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, src+"fn main()\n"+tc.body+"end\n")
			want := []struct {
				line, col int
				msg       string
			}{
				{4, 5, "the rule of Loud has effects (lambda calls io.print): a rule is a pure function of the value it checks"},
				{11, 5, "the rule of Sorted has effects (lambda calls io.print): a rule is a pure function of the value it checks"},
				{18, 5, "the rule of Filled has effects (lambda calls io.print): a rule is a pure function of the value it checks"},
				{29, 5, "the rule of Over has effects (lambda calls io.print): a rule is a pure function of the value it checks"},
			}
			if len(ds) != len(want) {
				t.Fatalf("diagnostics = %v, want %d", ds, len(want))
			}
			for i, w := range want {
				if ds[i].Line != w.line || ds[i].Col != w.col || ds[i].Message != w.msg || ds[i].Code != InvalidSubtypeCode {
					t.Errorf("diagnostic %d = %d:%d %q, want %d:%d %q", i, ds[i].Line, ds[i].Col, ds[i].Message, w.line, w.col, w.msg)
				}
			}
		})
	}
}

// A generic subtype's rule reaches, through its bounds, every impl of
// their interfaces the program has, each type of the program's that could
// be its argument: an effect in one is an error at the rule's `when` that
// names the impl, whether or not anything instantiates the subtype at
// that type. A rule whose bounds only a type of the program's own meets is
// checked as one a primitive meets is.
func TestSubtype_AGenericRuleIsCheckedThroughEveryImplOfItsBounds(t *testing.T) {
	const decls = "import std::io\n\n" +
		"interface Named\n    fn name(n: self) -> String\nend\n\n" +
		"struct Pet\n    called: String\nend\n\n" +
		"impl Named for Pet\n    fn name(p: Pet) -> String\n        p.called\n    end\nend\n\n"
	const loud = "struct Loud\n    n: Int\nend\n\n" +
		"impl Display for Loud\n    fn to_string(l: Loud) -> String\n        io.print(\"shown\")\n        \"loud ${l.n}\"\n    end\nend\n\n" +
		"impl Comparable for Loud\n    fn compare(a: Loud, b: Loud) -> Ordering\n        io.print(\"compared\")\n        Int.compare(a.n, b.n)\n    end\nend\n\n" +
		"impl Named for Loud\n    fn name(l: Loud) -> String\n        io.print(\"named\")\n        \"${l.n}\"\n    end\nend\n\n"
	const box = "struct Box<T>\n    v: T\nend\n\n" +
		"impl<T> Display for Box<T> where T: Display\n    fn to_string(b: Box<T>) -> String\n        io.print(\"boxed\")\n        \"box ${b.v}\"\n    end\nend\n\n"
	const rules = "subtype Shown<T> List<T> where T: Display\n" +
		"    when fn xs -> Iter.all_match?(xs, fn x -> Display.to_string(x) != \"\")\n" +
		"end\n" +
		"\n" +
		"subtype Sorted<T> List<T> where T: Comparable\n" +
		"    when fn xs -> Iter.zip(xs, Iter.drop(xs, 1)) |> Iter.all_match?(fn (a, b) -> a <= b)\n" +
		"end\n" +
		"\n" +
		"subtype Tagged<T> List<T> where T: Named\n" +
		"    when fn xs -> Iter.all_match?(xs, fn x -> Named.name(x) != \"\")\n" +
		"end\n" +
		"\n"
	const main = "fn main()\n    io.print(\"hi\")\nend\n"
	msg := func(name, effect string) string {
		return "the rule of " + name + " has effects (" + effect + "): a rule is a pure function of the value it checks"
	}
	type want struct {
		line, col int
		msg       string
	}
	for _, tc := range []struct {
		name, src string
		want      []want
	}{
		{"an impl of a type the program declares", decls + loud + rules + main, []want{
			{43, 5, msg("Shown", "Display.to_string for Loud calls io.print")},
			{47, 5, msg("Sorted", "Comparable.compare for Loud calls io.print")},
			{51, 5, msg("Tagged", "Named.name for Loud calls io.print")},
		}},
		{"an instance of a generic impl", decls + box + rules + "fn main()\n    io.print(Box{v: 1})\nend\n", []want{
			{29, 5, msg("Shown", "Display.to_string for Box<Int> calls io.print")},
		}},
		{"a rule only the program's own type meets the bounds of", decls +
			"subtype Listed<T> List<T> where T: Named\n    when fn xs ->\n        io.print(\"listing\")\n        Iter.all_match?(xs, fn x -> Named.name(x) != \"\")\n    end\nend\n\n" + main, []want{
			{18, 5, msg("Listed", "lambda calls io.print")},
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, tc.src)
			if len(ds) != len(tc.want) {
				t.Fatalf("diagnostics = %v, want %d", ds, len(tc.want))
			}
			for i, w := range tc.want {
				if ds[i].Line != w.line || ds[i].Col != w.col || ds[i].Message != w.msg || ds[i].Code != InvalidSubtypeCode {
					t.Errorf("diagnostic %d = %d:%d %q, want %d:%d %q", i, ds[i].Line, ds[i].Col, ds[i].Message, w.line, w.col, w.msg)
				}
			}
		})
	}
}

// A generic rule over bounds whose every impl in the program is pure is no
// error, at its declaration or at the program's uses of it.
func TestSubtype_AGenericRuleOverPureImplsIsAccepted(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n"+
		"\n"+
		"struct Quiet\n"+
		"    n: Int\n"+
		"end\n"+
		"\n"+
		"impl Display for Quiet\n"+
		"    fn to_string(q: Quiet) -> String\n"+
		"        \"quiet ${q.n}\"\n"+
		"    end\n"+
		"end\n"+
		"\n"+
		"impl Comparable for Quiet\n"+
		"    fn compare(a: Quiet, b: Quiet) -> Ordering\n"+
		"        Int.compare(a.n, b.n)\n"+
		"    end\n"+
		"end\n"+
		"\n"+
		"subtype Shown<T> List<T> where T: Display\n"+
		"    when fn xs -> Iter.all_match?(xs, fn x -> Display.to_string(x) != \"\")\n"+
		"end\n"+
		"\n"+
		"subtype Sorted<T> List<T> where T: Comparable\n"+
		"    when fn xs -> Iter.zip(xs, Iter.drop(xs, 1)) |> Iter.all_match?(fn (a, b) -> a <= b)\n"+
		"end\n"+
		"\n"+
		"fn main()\n"+
		"    io.inspect(Shown.option_from([Quiet{n: 1}]) |> Option.some?())\n"+
		"    io.inspect(Sorted.option_from([Quiet{n: 2}, Quiet{n: 1}]) |> Option.some?())\n"+
		"    s: Sorted<Int> = [1, 2]\n"+
		"    io.inspect(s)\n"+
		"end\n")
	if err != nil {
		t.Fatalf("the program does not load: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v", err)
	}
	if got, want := out.String(), "True\nFalse\n[1, 2]\n"; got != want {
		t.Errorf("output = %q, want %q", got, want)
	}
}

// A rule may call std's pure parsers and checks: a header parser, a
// signature parse and String.upper? are pure, so each rule runs when the
// program is compiled. A literal that breaks one is an error naming the
// rule, and literals that keep them load and run.
func TestSubtype_ARuleMayCallStdsPureParsers(t *testing.T) {
	const decls = "import\n" +
		"    std::http.Cookie\n" +
		"    std::io\n" +
		"    std::signatures.PublicKey\n" +
		"end\n" +
		"\n" +
		"subtype CookieHeader String\n" +
		"    when fn s -> Cookie.parse_header(s) |> Result.ok?()\n" +
		"end\n" +
		"\n" +
		"subtype PublicPem String\n" +
		"    when fn s -> PublicKey.from_pem(s) |> Result.ok?()\n" +
		"end\n" +
		"\n" +
		"subtype Shout String\n" +
		"    when fn s -> String.upper?(s)\n" +
		"end\n" +
		"\n"
	for _, tc := range []struct{ body, want string }{
		{"    c: CookieHeader = \"\"\n    io.inspect(c)\n",
			"\"\" is not a CookieHeader: `fn s -> Cookie.parse_header(s) |> Result.ok?()` is false"},
		{"    k: PublicPem = \"not a key\"\n    io.inspect(k)\n",
			"\"not a key\" is not a PublicPem: `fn s -> PublicKey.from_pem(s) |> Result.ok?()` is false"},
		{"    s: Shout = \"quiet\"\n    io.inspect(s)\n",
			"\"quiet\" is not a Shout: `fn s -> String.upper?(s)` is false"},
	} {
		ds := literalDiagnostics(t, decls+"fn main()\n"+tc.body+"end\n")
		if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
			t.Errorf("%s: diagnostics = %v, want one reading %q", strings.TrimSpace(tc.body), ds, tc.want)
		}
	}
	p, err := LoadSource("main", decls+"fn main()\n"+
		"    c: CookieHeader = \"a=1; b=2\"\n"+
		"    k: PublicPem = \"-----BEGIN PUBLIC KEY-----\\nMCowBQYDK2VwAyEAGb9ECWmEzf6FQbrBZ9w7lshQhqowtrbLDFw4rXAxZuE=\\n-----END PUBLIC KEY-----\\n\"\n"+
		"    s: Shout = \"LOUD\"\n"+
		"    io.inspect((c, String.length(k) > 0, s))\n"+
		"end\n")
	if err != nil {
		t.Fatalf("the program does not load: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v", err)
	}
	if got, want := out.String(), "(\"a=1; b=2\", True, \"LOUD\")\n"; got != want {
		t.Errorf("output = %q, want %q", got, want)
	}
}

func TestSubtype_OptionFromChecksTheChainWhenTheProgramRuns(t *testing.T) {
	p, err := LoadSource("main", subtypeChecksSrc+`fn main()
    io.inspect(Probability.option_from(0.25))
    io.inspect(Probability.option_from(1.25))
    io.inspect(Probability.option_from(-0.25))
    io.inspect(Port.option_from(8080))
    io.inspect(PositiveInt.option_from(0))
    io.inspect(per_slot(10, 3))
    io.inspect(Span.option_from({low: 2, high: 1}))
    io.inspect(Span.option_from({low: 1, high: 2}))
    q: Probability = 0.5
    io.inspect(chance(q))
    xs: List<Probability> = [0.1, 0.2]
    io.inspect(Iter.sum(xs))
    pair: Pair = [1, 2]
    io.inspect(pair)
    weights: Weights = {"a" => 0.5}
    io.inspect(weights)
end
`)
	if err != nil {
		t.Fatal(err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	const want = "Some(0.25)\nNone\nNone\nSome(8080)\nNone\n3\nNone\nSome(Span{low: 1, high: 2})\n50.0\n0.30000000000000004\n[1, 2]\n{\"a\" => 0.5}\n"
	if out.String() != want {
		t.Errorf("output = %q, want %q", out.String(), want)
	}
}

// A join of a subtype and an ancestor of it is that ancestor, and a
// literal in a later branch or element is its base's, not the earlier
// branch's subtype's (spec §4 *Chains and conversion*).
func TestSubtype_JoinsRunAsTheSharedAncestor(t *testing.T) {
	p, err := LoadSource("main", subtypeChecksSrc+`fn main()
    xs = [1, 2, 3]
    c = List.length(xs) > 5
    n = if c then List.length(xs) else -1
    io.inspect(n + 1)
    io.inspect([List.length(xs), -1])
    io.inspect(if c then Some(List.length(xs)) else Some(-2))
    io.inspect([Some(List.length(xs)), Some(-3), None])
    io.inspect({"a" => List.length(xs), "b" => -4})
end
`)
	if err != nil {
		t.Fatal(err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	const want = "0\n[3, -1]\nSome(-2)\n[Some(3), Some(-3), None]\n{\"a\" => 3, \"b\" => -4}\n"
	if out.String() != want {
		t.Errorf("output = %q, want %q", out.String(), want)
	}
}

// TestSubtype_ARuleThatTrapsIsFalseWhenTheProgramRuns: `option_from` is
// None for a value whose rule traps, up the chain too, and the program goes
// on; a trap outside a rule still stops it.
func TestSubtype_ARuleThatTrapsIsFalseWhenTheProgramRuns(t *testing.T) {
	p, err := LoadSource("main", `import std::io

subtype Ratio Int
    when fn n -> 10 / must NonZeroInt.option_from(n) > 1
end

subtype SmallRatio Ratio
    when fn n -> n < 5
end

struct Fraction
    top:    Int
    bottom: Int
    when fn f -> f.top / must NonZeroInt.option_from(f.bottom) < 1
end

fn main()
    io.inspect(Ratio.option_from(0))
    io.inspect(Ratio.option_from(2))
    io.inspect(SmallRatio.option_from(0))
    io.inspect(SmallRatio.option_from(3))
    io.inspect(Fraction.option_from({top: 1, bottom: 0}))
    zero = Iter.sum([0])
    io.inspect(10 / must NonZeroInt.option_from(zero))
end
`)
	if err != nil {
		t.Fatal(err)
	}
	var out strings.Builder
	err = p.Run(context.Background(), &out, nil, false)
	const want = "None\nSome(2)\nNone\nSome(3)\nNone\n"
	if out.String() != want {
		t.Errorf("output = %q, want %q", out.String(), want)
	}
	if err == nil || !strings.Contains(err.Error(), "found nothing") {
		t.Errorf("the trap outside a rule = %v, want it to stop the program", err)
	}
}

// A literal whose check the builder cannot find is an internal error at the
// literal, naming the subtype and the `option_from` it looked for, never a
// literal let through unchecked: the builder is made to miss the check
// (irbuild.PlantMissingSubtypeCheckForTest), as a linkage name built
// wrong did for a listed std module's ExitCode. A rule the program
// declares is reported at its `when` too, since its purity is checked
// through the same function.
func TestSubtype_ALiteralWhoseCheckIsMissingIsAnInternalError(t *testing.T) {
	type want struct {
		line, col int
		msg       string
	}
	for _, tc := range []struct {
		name, plant, src string
		want             []want
	}{
		{"a program's subtype", "Port",
			"subtype Port Int\n    when fn p -> p >= 1\nend\n\nfn main()\n    p: Port = 80\n    dbg p\nend\n",
			[]want{
				{2, 5, "internal: the check of Port's rule could not be found (Port.option_from)"},
				{6, 15, "internal: the check for this Port literal could not be found (Port.option_from)"},
			}},
		{"a listed std module's subtype", "ExitCode",
			"import std::process.Exit\n\nfn main() -> Result<Unit, Exit>\n    Err(Exit{code: 3})\nend\n",
			[]want{{4, 20, "internal: the check for this ExitCode literal could not be found (std/process.ExitCode.option_from)"}}},
		{"a parent's rule", "NonNegativeInt",
			"fn main()\n    n: PositiveInt = 5\n    dbg n\nend\n",
			[]want{{2, 22, "internal: the check for this PositiveInt literal could not be found (std/int.NonNegativeInt.option_from)"}}},
		{"a subtype of a tuple, by a tuple and by its elements", "Asc",
			"subtype Asc (Int, Int)\n    when fn p -> p.first <= p.second\nend\n\nfn main()\n    a: Asc = (1, 2)\n    dbg a\n    dbg Asc(3, 4)\nend\n",
			[]want{
				{2, 5, "internal: the check of Asc's rule could not be found (Asc.option_from)"},
				{6, 14, "internal: the check for this Asc literal could not be found (Asc.option_from)"},
				{8, 9, "internal: the check for this Asc literal could not be found (Asc.option_from)"},
			}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			restore := irbuild.PlantMissingSubtypeCheckForTest(tc.plant)
			defer restore()
			var ds Diagnostics
			for _, d := range literalDiagnostics(t, tc.src) {
				// A listed std module is lowered with the program, so its
				// own literals and rule are reported too; only main's are
				// this test's.
				if d.Path == "main.nomi" {
					ds = append(ds, d)
				}
			}
			if len(ds) != len(tc.want) {
				t.Fatalf("diagnostics = %v, want %d", ds, len(tc.want))
			}
			for i, w := range tc.want {
				d := ds[i]
				if d.Line != w.line || d.Col != w.col || d.Message != w.msg || d.Code != UncheckedSubtypeCode {
					t.Errorf("diagnostic %d = %d:%d %q (%s), want %d:%d %q (%s)", i, d.Line, d.Col, d.Message, d.Code, w.line, w.col, w.msg, UncheckedSubtypeCode)
				}
			}
		})
	}
}

// Every literal the checker types as a subtype is checked, whatever its
// form: a codepoint, and a grouped Decimal, typed literal or negated
// number, which the builder makes by lowering the literal; a tuple, a
// tuple's elements and a range in the call form; and the named literal and
// the empty map of a `type` with a rule, which the builder checks on the
// value the type wraps.
func TestSubtype_EveryFormOfLiteralIsChecked(t *testing.T) {
	const decls = "import std::duration.Duration\n" +
		"\n" +
		"subtype Vowel Codepoint\n" +
		"    when fn c -> c == 'a' or c == 'e'\n" +
		"end\n" +
		"\n" +
		"subtype PosDec Decimal\n" +
		"    when fn d -> d > 0d\n" +
		"end\n" +
		"\n" +
		"subtype Pos Int\n" +
		"    when fn n -> n > 0\n" +
		"end\n" +
		"\n" +
		"subtype Long Duration\n" +
		"    when fn d -> Duration.as_nanos(d) > 1_000_000_000\n" +
		"end\n" +
		"\n" +
		"subtype Asc (Int, Int)\n" +
		"    when fn p -> p.first <= p.second\n" +
		"end\n" +
		"\n" +
		"subtype Wide Range<Int>\n" +
		"    when fn r -> Range.contains?(r, 0)\n" +
		"end\n" +
		"\n" +
		"type Few List<Int>\n" +
		"    when fn xs -> List.length(xs) < 3\n" +
		"end\n" +
		"\n" +
		"type Filled Map<String, Int>\n" +
		"    when fn m -> Map.size(m) > 0\n" +
		"end\n" +
		"\n"
	for _, tc := range []struct{ body, want string }{
		{"    v: Vowel = 'b'\n    dbg v\n", "'b' is not a Vowel: `fn c -> c == 'a' or c == 'e'` is false"},
		{"    d: PosDec = (-1.5d)\n    dbg d\n", "(-1.5d) is not a PosDec: `fn d -> d > 0d` is false"},
		{"    d: PosDec = (0d)\n    dbg d\n", "0d is not a PosDec: `fn d -> d > 0d` is false"},
		{"    n: Pos = (-3)\n    dbg n\n", "(-3) is not a Pos: `fn n -> n > 0` is false"},
		{"    l: Long = (Duration\"1s\")\n    dbg l\n", "Duration\"1s\" is not a Long: `fn d -> Duration.as_nanos(d) > 1_000_000_000` is false"},
		{"    a: Asc = (2, 1)\n    dbg a\n", "this Asc literal breaks its rule: `fn p -> p.first <= p.second` is false"},
		{"    dbg Asc((2, 1))\n", "this Asc literal breaks its rule: `fn p -> p.first <= p.second` is false"},
		{"    dbg Asc(2, 1)\n", "this Asc literal breaks its rule: `fn p -> p.first <= p.second` is false"},
		{"    dbg Wide(1..3)\n", "this Wide literal breaks its rule: `fn r -> Range.contains?(r, 0)` is false"},
		{"    dbg Few[1, 2, 3]\n", "this Few literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
		{"    f: Few = [1, 2, 3]\n    dbg f\n", "this Few literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
		{"    dbg Filled{}\n", "this Filled literal breaks its rule: `fn m -> Map.size(m) > 0` is false"},
	} {
		ds := literalDiagnostics(t, decls+"fn main()\n"+tc.body+"end\n")
		if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
			t.Errorf("%s: diagnostics = %v, want one reading %q", strings.TrimSpace(tc.body), ds, tc.want)
		}
	}
	if _, err := LoadSource("main", decls+"fn main()\n    v: Vowel = 'a'\n    d: PosDec = (1.5d)\n    l: Long = (Duration\"2s\")\n    dbg (v, d, l)\n"+
		"    dbg (Asc(1, 2), Asc((1, 2)), Wide(0..3), Few[1], Filled{\"a\" => 1})\nend\n"); err != nil {
		t.Errorf("literals that keep their rules do not load: %v", err)
	}
}

// A validated type's rule is checked for effects at its `when` whether or
// not anything builds one, as a subtype's is: its `option_from` is its OptionFrom
// impl's, which the builder names with the interface's arguments.
func TestSubtype_AValidatedTypesRuleWithEffectsIsAnError(t *testing.T) {
	const src = "import std::io\n" +
		"\n" +
		"fn loud?(s: String) -> Bool\n" +
		"    io.print(\"checking\")\n" +
		"    String.contains?(s, \"@\")\n" +
		"end\n" +
		"\n" +
		"type Email String\n" +
		"    when loud?\n" +
		"end\n" +
		"\n" +
		"fn main()\n" +
		"    io.print(\"hi\")\n" +
		"end\n"
	ds := literalDiagnostics(t, src)
	const want = "the rule of Email has effects (loud? calls io.print): a rule is a pure function of the value it checks"
	if len(ds) != 1 || ds[0].Message != want || ds[0].Line != 9 || ds[0].Code != InvalidSubtypeCode {
		t.Errorf("diagnostics = %v, want one at line 9 reading %q", ds, want)
	}
}

// A rule with effects is one error, at its `when`, and a literal checked
// against it is not reported again, whatever has the rule: a subtype, a
// validated type, a validated struct, a generic subtype or a generic
// validated type.
func TestSubtype_ARuleWithEffectsIsReportedOnceForEveryKindOfType(t *testing.T) {
	const decls = "import std::io\n\nfn noisy?(n: Int) -> Bool\n    io.print(\"checking\")\n    n > 0\nend\n\n"
	for _, tc := range []struct{ name, decl, use string }{
		{"a subtype", "subtype Quiet Int\n    when noisy?\nend", "Quiet(6)"},
		{"a validated type", "type Loud Int\n    when noisy?\nend", "Loud(5)"},
		{"a validated struct", "struct Span\n    low: Int\n    high: Int\n    when fn s -> noisy?(s.high - s.low)\nend", "Span{low: 1, high: 2}"},
		{"a generic subtype", "subtype Many<T> List<T>\n    when fn xs -> noisy?(List.length(xs))\nend", "Many([1])"},
		{"a generic validated type", "type Short<T> List<T>\n    when fn xs -> noisy?(List.length(xs))\nend", "Short[1]"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+tc.decl+"\n\nfn main()\n    dbg "+tc.use+"\nend\n")
			when := 8 + strings.Count(tc.decl[:strings.Index(tc.decl, "when")], "\n")
			if len(ds) != 1 || !strings.HasPrefix(ds[0].Message, "the rule of ") || !strings.Contains(ds[0].Message, " has effects (") || ds[0].Line != when {
				t.Errorf("diagnostics = %v, want one at the rule's line %d saying it has effects", ds, when)
			}
		})
	}
}

// A rule reaches a program's hand-written Equatable only through a value of
// its type: Int64's rule, a std subtype's and a program's own subtype of
// Int compare and pass Ints, so an `equal` that prints does not make their
// literals uncheckable. A rule that compares values of the type, directly
// or as a Set's members, reaches it, and the error names it.
func TestSubtype_ARuleOverIntsReachesNoEquatableOfTheProgram(t *testing.T) {
	const decls = "import\n" +
		"    std::int.Int64\n" +
		"    std::io\n" +
		"end\n" +
		"\n" +
		"struct Score\n" +
		"    points: Int64\n" +
		"end\n" +
		"\n" +
		"impl Equatable for Score\n" +
		"    fn equal?(a: Score, b: Score) -> Bool\n" +
		"        io.print(\"compared\")\n" +
		"        a.points == b.points\n" +
		"    end\n" +
		"end\n" +
		"\n" +
		"impl Hashable for Score\n" +
		"    fn hash(s: Score) -> Int\n" +
		"        s.points\n" +
		"    end\n" +
		"end\n" +
		"\n" +
		"subtype Small Int\n" +
		"    when fn n -> n < 10\n" +
		"end\n" +
		"\n"
	p, err := LoadSource("main", decls+"fn main()\n"+
		"    a: Int64 = 7\n"+
		"    b: PositiveInt = 3\n"+
		"    c: Small = 9\n"+
		"    io.inspect(Score{points: a} == Score{points: 8})\n"+
		"    io.inspect((a, b, c))\n"+
		"end\n")
	if err != nil {
		t.Fatalf("the program does not load: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v", err)
	}
	if got, want := out.String(), "compared\nFalse\n(7, 3, 9)\n"; got != want {
		t.Errorf("output = %q, want %q", got, want)
	}

	for _, tc := range []struct{ rule, use, want string }{
		{"subtype Scored Score\n    when fn s -> s != Score{points: 0}\nend\n\n",
			"    io.inspect(Scored.option_from(Score{points: 1}))\n",
			"the rule of Scored has effects (Equatable.equal? for Score calls io.print): a rule is a pure function of the value it checks"},
		{"subtype Unique List<Score>\n    when fn xs -> Iter.count(Iter.to_set(xs)) == List.length(xs)\nend\n\n",
			"    io.inspect(Unique.option_from([Score{points: 1}]))\n",
			"the rule of Unique has effects (Equatable.equal? for Score calls io.print): a rule is a pure function of the value it checks"},
	} {
		ds := literalDiagnostics(t, decls+tc.rule+"fn main()\n"+tc.use+"end\n")
		if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
			t.Errorf("%s: diagnostics = %v, want one reading %q", strings.TrimSpace(tc.rule), ds, tc.want)
		}
	}
}

// A rule reaches a program's Display only through a value of its type: a
// rule that interpolates a Point in a tuple renders Point's Display, so a
// Display of another type that prints does not make the rule effectful. A
// rule that renders a value of the printing type reaches it, and the error
// names it.
func TestSubtype_ARuleReachesOnlyTheDisplayOfTypesItRenders(t *testing.T) {
	const decls = "import std::io\n\n" +
		"struct Loud\n    n: Int\nend\n\n" +
		"impl Display for Loud\n    fn to_string(l: Loud) -> String\n        io.print(\"shown\")\n        \"loud ${l.n}\"\n    end\nend\n\n" +
		"struct Point\n    x: Int\nend\n\n" +
		"derive Display for Point\n\n"
	p, err := LoadSource("main", decls+
		"subtype Shown Point\n    when fn p -> \"${(p, 1)}\" != \"\"\nend\n\n"+
		"fn main()\n    io.inspect(Shown.option_from(Point{x: 1}))\nend\n")
	if err != nil {
		t.Fatalf("the program does not load: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v", err)
	}
	if got, want := out.String(), "Some(Point{x: 1})\n"; got != want {
		t.Errorf("output = %q, want %q", got, want)
	}

	ds := literalDiagnostics(t, decls+
		"subtype Shown Point\n    when fn p -> \"${(p, Loud{n: p.x})}\" != \"\"\nend\n\n"+
		"fn main()\n    io.inspect(Shown.option_from(Point{x: 1}))\nend\n")
	const want = "the rule of Shown has effects (Display.to_string for Loud calls io.print): a rule is a pure function of the value it checks"
	if len(ds) != 1 || ds[0].Message != want || ds[0].Code != InvalidSubtypeCode {
		t.Errorf("a rule that renders a Loud: diagnostics = %v, want one reading %q", ds, want)
	}
}
