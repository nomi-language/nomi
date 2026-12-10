package vmhost

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// The literals of a generic subtype of a collection (spec §3 *Literal
// forms*, §4 *Generic subtypes*, *Literals, `try_from` and `unchecked`*):
// each form the spec gives a subtype's literal, the one headed by the
// subtype's own name among them, is checked against the rule at the
// literal's type arguments when the program is compiled.

const genericCollectionSubtypes = `subtype Short<T> List<T>
    when fn xs -> List.length(xs) <= 3
end

subtype Tiny<T> Short<T>
    when fn xs -> List.length(xs) <= 1
end

subtype Sorted<T> List<T> where T: Comparable
    when fn xs -> Iter.sort(xs) == xs
end

subtype Trio<T> Vector<T>
    when fn v -> Vector.length(v) == 3
end

subtype Some3<T> Set<T> where T: Hashable
    when fn s -> Set.size(s) <= 3
end

subtype Few<K, V> Map<K, V>
    when fn m -> Map.size(m) <= 2
end

subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end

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

// A literal headed by a subtype's own name runs as the unnamed literal
// where the subtype is expected does, for a generic subtype and any other,
// whatever the literal's shape and wherever it stands, the empty forms
// included.
func TestSubtype_ALiteralHeadedByASubtypesNameRuns(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+genericCollectionSubtypes+`fn total(xs: List<Int>) -> Int
    Iter.sum(xs)
end

fn first(xs: NonEmptyList<Int>) -> Int
    NonEmptyList.first(xs)
end

fn main()
    n = 7
    io.inspect(Short[1, 2])
    io.inspect(Pair[1, 2])
    io.inspect(Tiny[1])
    io.inspect(Trio[1, 2, 3])
    io.inspect(Some3[1, 2])
    io.inspect(Few{"a" => 1})
    empty: Few<String, Int> = Few{}
    io.inspect(empty)
    none: Short<String> = Short[]
    io.inspect(none)
    io.inspect(Sorted["a", "b"])
    io.inspect(NonEmptyList[1, 2])
    io.inspect(first(NonEmptyList[n, n + 1]))
    io.inspect(NonEmptyVector[n])
    io.inspect(NonEmptySet[n])
    io.inspect(NonEmptyMap{n => "seven"})
    io.inspect(count(Short["a"]))
    io.inspect(size(Few{"a" => 1}))
    io.inspect(total(Pair[1, 2]))
    wide: List<Int> = Pair[3, 4]
    io.inspect(wide)
    positive: Short<PositiveInt> = Short[1, 2]
    io.inspect(positive)
    nested: List<Short<Int>> = [Short[1], [2]]
    io.inspect(nested)
    opt: Option<Short<Int>> = Some(Short[1])
    io.inspect(opt)
    io.inspect(Short[Short[1], Short[2, 3]])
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
		`[1]`,
		`Vector[1, 2, 3]`,
		`Set[1, 2]`,
		`{"a" => 1}`,
		`{}`,
		`[]`,
		`["a", "b"]`,
		`[1, 2]`,
		`7`,
		`Vector[7]`,
		`Set[7]`,
		`{7 => "seven"}`,
		`1`,
		`1`,
		`3`,
		`[3, 4]`,
		`[1, 2]`,
		`[[1], [2]]`,
		`Some([1])`,
		`[[1], [2, 3]]`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

// A literal headed by a subtype's name that breaks a rule is the one error
// at the literal that names the rule, as the unnamed literal's is, and so is
// one with an element computed when the program runs.
func TestSubtype_ALiteralHeadedByASubtypesNameIsCheckedWhenTheProgramIsCompiled(t *testing.T) {
	for _, tc := range []struct{ name, body, want, code string }{
		{"a generic subtype of a list", "    dbg Short[1, 2, 3, 4]\n",
			"this Short<Int> literal breaks its rule: `fn xs -> List.length(xs) <= 3` is false", InvalidSubtypeCode},
		{"a subtype of a list", "    dbg Pair[1]\n",
			"this Pair literal breaks its rule: `fn xs -> List.length(xs) == 2` is false", InvalidSubtypeCode},
		{"an empty literal", "    p: Pair = Pair[]\n    dbg p\n",
			"this Pair literal breaks its rule: `fn xs -> List.length(xs) == 2` is false", InvalidSubtypeCode},
		{"the rule of a generic parent", "    dbg Tiny[1, 2, 3, 4]\n",
			"this Tiny<Int> literal breaks the rule of Short<Int>, a supertype of it: `fn xs -> List.length(xs) <= 3` is false", InvalidSubtypeCode},
		{"a generic subtype of a vector", "    dbg Trio[1, 2]\n",
			"this Trio<Int> literal breaks its rule: `fn v -> Vector.length(v) == 3` is false", InvalidSubtypeCode},
		{"a generic subtype of a set", "    dbg Some3[1, 2, 3, 4]\n",
			"this Some3<Int> literal breaks its rule: `fn s -> Set.size(s) <= 3` is false", InvalidSubtypeCode},
		{"a generic subtype of a map", "    dbg Few{\"a\" => 1, \"b\" => 2, \"c\" => 3}\n",
			"this Few<String, Int> literal breaks its rule: `fn m -> Map.size(m) <= 2` is false", InvalidSubtypeCode},
		{"an empty literal of a std subtype of a map", "    m: NonEmptyMap<String, Int> = NonEmptyMap{}\n    dbg m\n",
			"this NonEmptyMap<String, Int> literal breaks its rule: `fn m -> Map.size(m) > 0` is false", InvalidSubtypeCode},
		{"an empty literal of a std subtype of a list", "    xs: NonEmptyList<Int> = NonEmptyList[]\n    dbg xs\n",
			"this NonEmptyList<Int> literal breaks its rule: `fn list -> not Iter.empty?(list)` is false", InvalidSubtypeCode},
		{"an element of the instance expected", "    s: Short<PositiveInt> = Short[1, 0]\n    dbg s\n",
			"0 is not a PositiveInt: PositiveInt is a subtype of NonZeroInt, and NonZeroInt's rule `fn n -> n != 0` is false", InvalidSubtypeCode},
		{"an argument", "    dbg count(Short[1, 2, 3, 4])\n",
			"this Short<Int> literal breaks its rule: `fn xs -> List.length(xs) <= 3` is false", InvalidSubtypeCode},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, genericCollectionSubtypes+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != tc.code {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A head that names another file's subtype through its module, through an
// alias of its import or through a typealias builds that subtype.
func TestSubtype_ALiteralHeadedByAnotherFilesSubtypeRuns(t *testing.T) {
	const lib = "pub subtype Short<T> List<T>\n" +
		"    when fn xs -> List.length(xs) <= 3\n" +
		"end\n" +
		"\n" +
		"pub subtype Scores Map<String, Int>\n" +
		"    when fn m -> Map.size(m) < 5\n" +
		"end\n"
	const imports = "import\n    lib\n    lib.Short as Brief\nend\n\ntypealias Ints Brief<Int>\n\n"
	load := func(t *testing.T, body string) (*Program, error) {
		dir := t.TempDir()
		for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": imports + "fn main()\n" + body + "end\n"} {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		return Load(filepath.Join(dir, "main.nomi"))
	}
	p, err := load(t, "    dbg lib.Short[1, 2]\n    dbg lib.Scores{\"a\" => 1}\n    dbg lib.Scores{}\n    dbg Brief[\"a\"]\n    dbg Ints[3]\n")
	if err != nil {
		t.Fatalf("the program does not load, and a subtype of a collection takes the named literal: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := "dbg line 9: lib.Short[1, 2] = [1, 2]\n" +
		"dbg line 10: lib.Scores{\"a\" => 1} = {\"a\" => 1}\n" +
		"dbg line 11: lib.Scores{} = {}\n" +
		"dbg line 12: Brief[\"a\"] = [\"a\"]\n" +
		"dbg line 13: Ints[3] = [3]\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
	_, err = load(t, "    dbg lib.Short[1, 2, 3, 4]\n")
	if err == nil {
		t.Fatal("the program loads, and the literal breaks the rule of lib.Short")
	}
	var ds Diagnostics
	if !errors.As(err, &ds) {
		t.Fatalf("the load failed with %T %v; want diagnostics", err, err)
	}
	if msg := "this Short<Int> literal breaks its rule: `fn xs -> List.length(xs) <= 3` is false"; len(ds) != 1 || ds[0].Message != msg {
		t.Errorf("diagnostics = %v, want one reading %q", ds, msg)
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
		{"a list named for the subtype", "Short<%s>", "Short[", "]"},
		{"a vector named for the subtype", "Wide<%s>", "Wide[", "]"},
		{"a set named for the subtype", "Some3<%s>", "Some3[", "]"},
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
		src := genericCollectionSubtypes + "subtype Wide<T> Vector<T>\n" +
			"    when fn v -> Vector.length(v) < 9\n" +
			"end\n" +
			"\n" +
			"fn main()\n" +
			"    " + binding + "\n    dbg v\nend\n"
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
		t.Run("a named map's values of "+el.name, func(t *testing.T) {
			check(t, "Few<String, "+el.ty+">", `Few{"k" => `+el.one+`}`)
		})
		t.Run("a named map's keys of "+el.name, func(t *testing.T) {
			check(t, "Few<"+el.ty+", Int>", "Few{"+el.one+" => 1}")
		})
	}
	t.Run("an empty map", func(t *testing.T) {
		check(t, "Few<String, Int>", "{}")
	})
	t.Run("an empty named map", func(t *testing.T) {
		check(t, "Few<String, Int>", "Few{}")
	})
	if want := 8*15 + 5*14 + 2; ran != want || loaded != ran {
		t.Errorf("%d of %d literals loaded, want %d", loaded, ran, want)
	}
}
