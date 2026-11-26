package vmhost

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// The literals of a generic subtype of a collection (spec §4 *Generic
// subtypes*, *Literals, `try_from` and `unchecked`*): each form the spec
// gives a subtype's literal is checked against the rule at the literal's
// type arguments when the program is compiled, and a literal headed by the
// subtype's own name, which the spec gives no meaning, is an error of the
// checker's and never an internal one.

const genericCollectionSubtypes = `subtype Short<T> List<T> when fn xs -> List.length(xs) <= 3

subtype Tiny<T> Short<T> when fn xs -> List.length(xs) <= 1

subtype Sorted<T> List<T> where T: Comparable when fn xs -> Iter.sort(xs) == xs

subtype Trio<T> Vector<T> when fn v -> Vector.length(v) == 3

subtype Some3<T> Set<T> where T: Hashable when fn s -> Set.size(s) <= 3

subtype Few<K, V> Map<K, V> when fn m -> Map.size(m) <= 2

subtype Pair List<Int> when fn xs -> List.length(xs) == 2

fn count<T>(xs: Short<T>) -> Int
    List.length(xs)
end

fn size(m: Few<String, Int>) -> Int
    Map.size(m)
end

`

// Every form runs: the unnamed literal where the subtype is expected, the
// call form, a literal headed by the collection's name, an argument that
// solves the type parameter, a generic subtype of a generic subtype, one of
// two type parameters, one whose rule calls a std generic function, and a
// literal nested in a list, a map, a tuple and a generic call.
func TestSubtype_AGenericSubtypesCollectionLiteralsRun(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+genericCollectionSubtypes+`fn main()
    a: Short<Int> = [1, 2]
    io.inspect(a)
    io.inspect(Short([1, 2]))
    io.inspect(count(["a", "b"]))
    b: Tiny<String> = ["x"]
    io.inspect(b)
    io.inspect(Tiny([1]))
    c: Few<String, Int> = {"a" => 1}
    io.inspect(c)
    io.inspect(size({"a" => 1, "b" => 2}))
    io.inspect(Few({"a" => 1}))
    empty: Few<String, Int> = {}
    io.inspect(empty)
    d: Sorted<Int> = [1, 2, 3]
    io.inspect(d)
    io.inspect(Sorted(["a", "b"]))
    e: Trio<Int> = [1, 2, 3]
    io.inspect(e)
    f: Trio<Int> = Vector[1, 2, 3]
    io.inspect(f)
    io.inspect(Trio(Vector[4, 5, 6]))
    g: Some3<Int> = Set[1, 2]
    io.inspect(g)
    h: Some3<String> = ["a"]
    io.inspect(h)
    nested: List<Short<Int>> = [[1], [2, 3]]
    io.inspect(nested)
    held: Map<String, Short<Int>> = {"k" => [1]}
    io.inspect(held)
    opt: Option<Short<Int>> = Some([1])
    io.inspect(opt)
    both: (Short<Int>, Few<String, Int>) = ([1], {"a" => 1})
    io.inspect(both)
    deep: Short<Short<Int>> = [[1], [2]]
    io.inspect(deep)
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
		`[1, 2]`,
		`[1, 2]`,
		`2`,
		`["x"]`,
		`[1]`,
		`{"a" => 1}`,
		`2`,
		`{"a" => 1}`,
		`{}`,
		`[1, 2, 3]`,
		`["a", "b"]`,
		`Vector[1, 2, 3]`,
		`Vector[1, 2, 3]`,
		`Vector[4, 5, 6]`,
		`Set[1, 2]`,
		`Set["a"]`,
		`[[1], [2, 3]]`,
		`{"k" => [1]}`,
		`Some([1])`,
		`([1], {"a" => 1})`,
		`[[1], [2]]`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

// Each form whose literal breaks the rule is the one error at the literal
// that names the rule, at the literal's type arguments.
func TestSubtype_AGenericSubtypesCollectionLiteralsAreCheckedWhenTheProgramIsCompiled(t *testing.T) {
	const short = "`fn xs -> List.length(xs) <= 3` is false"
	for _, tc := range []struct{ name, body, want string }{
		{"an annotated list", "    a: Short<Int> = [1, 2, 3, 4]\n    dbg a\n",
			"this Short<Int> literal breaks its rule: " + short},
		{"the call form", "    dbg Short([1, 2, 3, 4])\n",
			"this Short<Int> literal breaks its rule: " + short},
		{"an argument", "    dbg count([\"a\", \"b\", \"c\", \"d\"])\n",
			"this Short<String> literal breaks its rule: " + short},
		{"a generic subtype of a generic subtype", "    b: Tiny<String> = [\"x\", \"y\"]\n    dbg b\n",
			"this Tiny<String> literal breaks its rule: `fn xs -> List.length(xs) <= 1` is false"},
		{"the rule of a generic parent", "    b: Tiny<Int> = [1, 2, 3, 4]\n    dbg b\n",
			"this Tiny<Int> literal breaks the rule of Short<Int>, a supertype of it: " + short},
		{"two type parameters", "    c: Few<String, Int> = {\"a\" => 1, \"b\" => 2, \"c\" => 3}\n    dbg c\n",
			"this Few<String, Int> literal breaks its rule: `fn m -> Map.size(m) <= 2` is false"},
		{"a map argument", "    dbg size({\"a\" => 1, \"b\" => 2, \"c\" => 3})\n",
			"this Few<String, Int> literal breaks its rule: `fn m -> Map.size(m) <= 2` is false"},
		{"a rule that calls a std generic function", "    d: Sorted<Int> = [3, 2, 1]\n    dbg d\n",
			"this Sorted<Int> literal breaks its rule: `fn xs -> Iter.sort(xs) == xs` is false"},
		{"an annotated vector", "    e: Trio<Int> = [1, 2]\n    dbg e\n",
			"this Trio<Int> literal breaks its rule: `fn v -> Vector.length(v) == 3` is false"},
		{"a vector headed by its collection", "    e: Trio<Int> = Vector[1, 2]\n    dbg e\n",
			"this Trio<Int> literal breaks its rule: `fn v -> Vector.length(v) == 3` is false"},
		{"a set headed by its collection", "    g: Some3<Int> = Set[1, 2, 3, 4]\n    dbg g\n",
			"this Some3<Int> literal breaks its rule: `fn s -> Set.size(s) <= 3` is false"},
		{"an element of a list", "    n: List<Short<Int>> = [[1], [2, 3, 4, 5]]\n    dbg n\n",
			"this Short<Int> literal breaks its rule: " + short},
		{"a value of a map", "    m: Map<String, Short<Int>> = {\"k\" => [1, 2, 3, 4]}\n    dbg m\n",
			"this Short<Int> literal breaks its rule: " + short},
		{"an argument of a generic call", "    o: Option<Short<Int>> = Some([1, 2, 3, 4])\n    dbg o\n",
			"this Short<Int> literal breaks its rule: " + short},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, genericCollectionSubtypes+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A literal headed by a subtype's own name is the checker's error at the
// name, for a generic subtype and any other, whatever the literal's shape
// and wherever it stands. The builder is asked for none of them, so none
// is the internal error of a check that could not be built.
func TestSubtype_ALiteralHeadedByASubtypesNameIsRefused(t *testing.T) {
	for _, tc := range []struct{ name, body, head string }{
		{"a generic subtype of a list", "    dbg Short[1, 2]\n", "Short"},
		{"a subtype of a list", "    dbg Pair[1, 2]\n", "Pair"},
		{"a generic subtype of a generic subtype", "    dbg Tiny[1]\n", "Tiny"},
		{"a generic subtype of a vector", "    dbg Trio[1, 2, 3]\n", "Trio"},
		{"a generic subtype of a set", "    dbg Some3[1, 2]\n", "Some3"},
		{"a generic subtype of a map", "    dbg Few{\"a\" => 1}\n", "Few"},
		{"an empty literal of a generic subtype of a map", "    m: Few<String, Int> = Few{}\n    dbg m\n", "Few"},
		{"a std subtype", "    dbg NonEmptyList[1, 2]\n", "NonEmptyList"},
		{"an argument", "    dbg count(Short[\"a\"])\n", "Short"},
		{"an element of a literal", "    n: List<Short<Int>> = [Short[1], [2]]\n    dbg n\n", "Short"},
		{"a literal that breaks the rule", "    dbg Short[1, 2, 3, 4]\n", "Short"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, genericCollectionSubtypes+"fn main()\n"+tc.body+"end\n")
			want := "`" + tc.head + "` is a subtype and has no named literal: its call form `" + tc.head + "(...)` takes the literal"
			if len(ds) != 1 || ds[0].Message != want || ds[0].Code != analysis.SubtypeNamedLitCode {
				t.Errorf("diagnostics = %v, want one reading %q (%s)", ds, want, analysis.SubtypeNamedLitCode)
			}
		})
	}
}

// A head that names another file's subtype through its module or through
// an alias is refused at the whole name, and its help writes the call form
// as the head is written. The call forms load.
func TestSubtype_ALiteralHeadedByAnotherFilesSubtypeIsRefused(t *testing.T) {
	const lib = "pub subtype Short<T> List<T> when fn xs -> List.length(xs) <= 3\n\n" +
		"pub subtype Scores Map<String, Int> when fn m -> Map.size(m) < 5\n"
	const imports = "import\n    lib\n    lib.Short as Brief\nend\n\n"
	load := func(t *testing.T, body string) error {
		dir := t.TempDir()
		for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": imports + "fn main()\n" + body + "end\n"} {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		_, err := Load(filepath.Join(dir, "main.nomi"))
		return err
	}
	err := load(t, "    dbg lib.Short[1, 2]\n    dbg lib.Scores{\"a\" => 1}\n    dbg lib.Scores{}\n    dbg Brief[1, 2]\n")
	if err == nil {
		t.Fatal("the program loads, and a subtype has no named literal")
	}
	var ds Diagnostics
	if !errors.As(err, &ds) {
		t.Fatalf("the load failed with %T %v; want diagnostics", err, err)
	}
	want := []struct {
		line, col, endCol int
		ty, head, call    string
	}{
		{7, 9, 18, "Short", "lib.Short", "lib.Short([1, 2])"},
		{8, 9, 19, "Scores", "lib.Scores", `lib.Scores({"a" => 1})`},
		{9, 9, 19, "Scores", "lib.Scores", "lib.Scores({})"},
		{10, 9, 14, "Short", "Brief", "Brief([1, 2])"},
	}
	if len(ds) != len(want) {
		t.Fatalf("diagnostics = %v, want %d", ds, len(want))
	}
	for i, w := range want {
		d := ds[i]
		msg := "`" + w.ty + "` is a subtype and has no named literal: its call form `" + w.head + "(...)` takes the literal"
		help := "write `" + w.call + "`, which is checked as a " + w.ty + " when the program is compiled"
		if d.Line != w.line || d.Col != w.col || d.EndCol != w.endCol || d.Message != msg || d.Code != analysis.SubtypeNamedLitCode {
			t.Errorf("diagnostic %d = %d:%d-%d %q (%s), want %d:%d-%d %q", i, d.Line, d.Col, d.EndCol, d.Message, d.Code, w.line, w.col, w.endCol, msg)
		}
		if len(d.Hints) != 1 || d.Hints[0] != help {
			t.Errorf("diagnostic %d's help = %q, want %q", i, d.Hints, help)
		}
	}
	if err := load(t, "    dbg lib.Short([1, 2])\n    dbg lib.Scores({\"a\" => 1})\n    dbg lib.Scores({})\n    dbg Brief([1, 2])\n"); err != nil {
		t.Errorf("the call forms do not load: %v", err)
	}
}

// The builder makes the check of every collection literal the checker
// records for a subtype (irbuild.SubtypeSite), whatever its elements are:
// each element form a subtype's literal may hold, in a list, a vector, a
// set and a map, loads with no diagnostic. A literal whose check could not
// be built would be the internal error UncheckedSubtypeCode.
func TestSubtype_EveryCollectionLiteralOfAGenericSubtypeBuildsItsCheck(t *testing.T) {
	// Each element type, with one literal of it and then two more forms.
	elems := []struct{ name, ty, one, more string }{
		{"Ints", "Int", "-1", ", (2), 100000000000000000000000000000"},
		{"Floats", "Float", "1.5", ", -2.5"},
		{"Decimals", "Decimal", "1.5d", ", -2d"},
		{"Strings", "String", `"a"`, `, """b"""`},
		{"Bools", "Bool", "True", ", False"},
		{"codepoints", "Codepoint", "'a'", ", 'b'"},
		{"typed literals", "Duration", `Duration"1s"`, `, Duration"2m"`},
		{"a subtype's literals", "PositiveInt", "1", ", 2"},
		{"tuples", "(Int, String)", `(1, "a")`, `, (2, "b")`},
		{"lists", "List<Int>", "[1]", ", [], [2, 3]"},
		{"vectors", "Vector<Int>", "Vector[1]", ", Vector[]"},
		{"sets", "Set<Int>", "Set[1]", ", Set[]"},
		{"maps", "Map<String, Int>", `{"a" => 1}`, ", {}"},
		{"literals of the subtype", "Short<Int>", "[1]", ", [2]"},
	}
	shapes := []struct{ name, ty, open, close string }{
		{"a list", "Short<%s>", "[", "]"},
		{"a vector", "Wide<%s>", "[", "]"},
		{"a headed vector", "Wide<%s>", "Vector[", "]"},
		{"a set", "Some3<%s>", "[", "]"},
		{"a headed set", "Some3<%s>", "Set[", "]"},
	}
	ran, loaded := 0, 0
	// check loads `v: ty = lit`, or `v = lit` for a ty of "".
	check := func(t *testing.T, ty, lit string) {
		ran++
		binding := "v: " + ty + " = " + lit
		if ty == "" {
			binding = "v = " + lit
		}
		// Wide is a vector of any length under nine, where Trio's rule
		// wants three elements.
		src := genericCollectionSubtypes + "subtype Wide<T> Vector<T> when fn v -> Vector.length(v) < 9\n\n" +
			"fn main()\n    " + binding + "\n    dbg v\nend\n"
		if strings.Contains(binding, "Duration") {
			src = "import std::duration.Duration\n\n" + src
		}
		if _, err := LoadSource("main", src); err != nil {
			t.Errorf("%s does not load: %v", binding, err)
			return
		}
		loaded++
	}
	for _, sh := range shapes {
		for _, el := range elems {
			ty := strings.Replace(sh.ty, "%s", el.ty, 1)
			t.Run(sh.name+" of "+el.name, func(t *testing.T) {
				check(t, ty, sh.open+el.one+el.more+sh.close)
			})
		}
		t.Run(sh.name+" of nothing", func(t *testing.T) {
			check(t, strings.Replace(sh.ty, "%s", "Int", 1), sh.open+sh.close)
		})
	}
	for _, el := range elems {
		// The call form solves its type argument from the literal.
		t.Run("a list in the call form of "+el.name, func(t *testing.T) {
			check(t, "", "Short(["+el.one+el.more+"])")
		})
		t.Run("a map's values of "+el.name, func(t *testing.T) {
			check(t, "Few<String, "+el.ty+">", `{"k" => `+el.one+`}`)
		})
		t.Run("a map's keys of "+el.name, func(t *testing.T) {
			check(t, "Few<"+el.ty+", Int>", "{"+el.one+" => 1}")
		})
	}
	t.Run("an empty map", func(t *testing.T) {
		check(t, "Few<String, Int>", "{}")
	})
	if want := 5*15 + 3*14 + 1; ran != want || loaded != ran {
		t.Errorf("%d of %d literals loaded, want %d", loaded, ran, want)
	}
}
