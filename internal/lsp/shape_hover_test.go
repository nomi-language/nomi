package lsp

import (
	"strings"
	"testing"
)

// The declarations every shape-hover case reads.
const shapeHoverDecls = `import std::io

/// A point on the plane.
struct Point
  x: Int
  y: Int
end

/// A shape.
enum Shape
  /// A round one.
  Circle { radius: Float }
  Square(Float)
  Dot
end

/// Tags of a post.
type Tags Set<String> end

/// A walk.
type Path Vector<Int> end

/// Settings by name.
type Kvs Map<String, Int> end

/// Two of a kind.
type Pair (Int, Int) end

`

type shapeHoverCase struct {
	name string
	body string
	// want are substrings the hover holds; an empty want asks for no hover.
	want []string
	not  []string
}

func runShapeHoverCases(t *testing.T, decls string, cases []shapeHoverCase) {
	t.Helper()
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got := hoverText(t, "shape", decls+tc.body)
			if len(tc.want) == 0 && got != "" {
				t.Fatalf("hover = %q, want none", got)
			}
			if len(tc.want) > 0 && got == "" {
				t.Fatalf("no hover, want %q", tc.want)
			}
			for _, w := range tc.want {
				if !strings.Contains(got, w) {
					t.Errorf("hover = %q, want it to hold %q", got, w)
				}
			}
			for _, n := range tc.not {
				if strings.Contains(got, n) {
					t.Errorf("hover = %q, want it not to hold %q", got, n)
				}
			}
		})
	}
}

const pointCard = "struct Point\n    x: Int\n    y: Int\nend"

// A struct literal's head, its name and its brackets answer with the
// struct and its doc.
func TestHover_StructLiteralHeadAndClose(t *testing.T) {
	use := "\n  io.inspect(p)\nend\n"
	runShapeHoverCases(t, shapeHoverDecls, []shapeHoverCase{
		{"the #", "fn main()\n  p = ▮Point{x: 1, y: 2}" + use, []string{pointCard, "A point on the plane."}, nil},
		{"the name", "fn main()\n  p = Po▮int{x: 1, y: 2}" + use, []string{pointCard, "A point on the plane."}, nil},
		{"the opening brace", "fn main()\n  p = Point▮{x: 1, y: 2}" + use, []string{pointCard, "A point on the plane."}, nil},
		{"the closing brace", "fn main()\n  p = Point{x: 1, y: 2▮}" + use, []string{pointCard, "A point on the plane."}, nil},
		{"the closing brace on its own line", "fn main()\n  p = Point{\n    x: 1,\n    y: 2,\n  ▮}" + use, []string{pointCard, "A point on the plane."}, nil},
		{"a file-qualified name", "import std::startup\n\nfn main()\n  p = ▮startup.Startup{env: {}, args: []}" + use, []string{"struct Startup"}, nil},
		{"a field is unchanged", "fn main()\n  p = Point{▮x: 1, y: 2}" + use, []string{"x: Int"}, []string{"struct Point"}},
		{"a value is its own", "fn main()\n  p = Point{x: 1, y: ▮2}" + use, []string{"2: Int"}, []string{"struct Point"}},
		{"a comma shows nothing", "fn main()\n  p = Point{x: 1▮, y: 2}" + use, nil, nil},
	})
}

// `{` and its closing brace answer with the struct the expected type made
// it, or with the anonymous struct's type.
func TestHover_UnnamedStructLiteral(t *testing.T) {
	runShapeHoverCases(t, shapeHoverDecls, []shapeHoverCase{
		{"the . of a target-typed literal", "fn main()\n  p: Point = ▮{x: 1, y: 2}\n  io.inspect(p)\nend\n", []string{pointCard, "*from the expected type*", "A point on the plane."}, nil},
		{"its brace", "fn main()\n  p: Point = ▮{x: 1, y: 2}\n  io.inspect(p)\nend\n", []string{pointCard, "*from the expected type*"}, nil},
		{"its closing brace", "fn main()\n  p: Point = {x: 1, y: 2▮}\n  io.inspect(p)\nend\n", []string{pointCard, "*from the expected type*"}, nil},
		{"an anonymous struct", "fn main()\n  p = ▮{x: 1, y: \"a\"}\n  io.inspect(p.x)\nend\n", []string{"```nomi\nanonymous struct {x: Int, y: String}\n```"}, []string{"struct Point"}},
		{"a binding of an anonymous struct keeps its form", "fn main()\n  ▮p = {x: 1, y: \"a\"}\n  io.inspect(p.x)\nend\n", []string{"p: {x: Int, y: String}"}, []string{"anonymous"}},
	})
}

// A struct-variant literal's head answers with the variant and its enum.
func TestHover_VariantStructLiteral(t *testing.T) {
	use := "\n  io.inspect(s)\nend\n"
	circle := "Shape.Circle { radius: Float }"
	runShapeHoverCases(t, shapeHoverDecls, []shapeHoverCase{
		{"the # of the qualified form", "fn main()\n  s = ▮Shape.Circle{radius: 1.0}" + use, []string{circle, "A round one."}, []string{"from the expected type"}},
		{"the enum name", "fn main()\n  s = Sh▮ape.Circle{radius: 1.0}" + use, []string{circle}, nil},
		{"the brace", "fn main()\n  s = Shape.Circle▮{radius: 1.0}" + use, []string{circle}, nil},
		{"the . of the dot form", "fn main()\n  s: Shape = ▮.Circle{radius: 1.0}" + use, []string{"```nomi\nenum Shape\n    Circle { radius: Float }\n    Square Float\n    Dot\nend\n```", "*`Shape` from the expected type*", "A shape."}, []string{"A round one."}},
		{"the name of the dot form", "fn main()\n  s: Shape = .Cir▮cle{radius: 1.0}" + use, []string{circle, "*`Shape` from the expected type*"}, nil},
		{"the closing brace of the dot form", "fn main()\n  s: Shape = .Circle{radius: 1.0▮}" + use, []string{circle, "*`Shape` from the expected type*"}, nil},
	})
}

// The unnamed collection and tuple literals answer with their full type on
// the head and on the closing bracket; an element answers as it did.
func TestHover_CollectionLiteral(t *testing.T) {
	runShapeHoverCases(t, shapeHoverDecls, []shapeHoverCase{
		{"the name of Set[", "fn main()\n  s = ▮Set[\"a\"]\n  io.inspect(s)\nend\n", []string{"```nomi\nSet<String>\n```"}, nil},
		{"the [ of Set[", "fn main()\n  s = Set▮[\"a\"]\n  io.inspect(s)\nend\n", []string{"```nomi\nSet<String>\n```"}, nil},
		{"the ] of Set[", "fn main()\n  s = Set[\"a\"▮]\n  io.inspect(s)\nend\n", []string{"```nomi\nSet<String>\n```"}, nil},
		{"the [ of Vector[", "fn main()\n  v = Vector▮[1, 2]\n  io.inspect(v)\nend\n", []string{"```nomi\nVector<Int>\n```"}, nil},
		{"{", "fn main()\n  m = ▮{\"a\" => 1}\n  io.inspect(m)\nend\n", []string{"```nomi\nMap<String, Int>\n```"}, nil},
		{"(", "fn main()\n  p = ▮(1, \"a\")\n  io.inspect(p)\nend\n", []string{"```nomi\ntuple (Int, String)\n```"}, nil},
		{"the ) of (", "fn main()\n  p = (1, \"a\"▮)\n  io.inspect(p)\nend\n", []string{"```nomi\ntuple (Int, String)\n```"}, nil},
		{"a binding of a tuple keeps its form", "fn main()\n  ▮p = (1, \"a\")\n  io.inspect(p)\nend\n", []string{"p: (Int, String)"}, []string{"tuple"}},
		{"a multi-line map's closing brace", "fn main()\n  m = {\n    \"a\" => 1,\n    \"b\" => 2,\n  ▮}\n  io.inspect(m)\nend\n", []string{"```nomi\nMap<String, Int>\n```"}, nil},
		{"a list", "fn main()\n  xs = ▮[1, 2]\n  io.inspect(xs)\nend\n", []string{"```nomi\nList<Int>\n```"}, nil},
		{"an element is its own", "fn main()\n  m = {\"a\" => ▮1}\n  io.inspect(m)\nend\n", []string{"1: Int"}, []string{"Map<"}},
		{"=> shows nothing", "fn main()\n  m = {\"a\" =▮> 1}\n  io.inspect(m)\nend\n", nil, nil},
	})
}

// A named collection or tuple literal answers with the type it names, the
// shape that type is built on, and its doc.
func TestHover_NamedCollectionLiteral(t *testing.T) {
	runShapeHoverCases(t, shapeHoverDecls, []shapeHoverCase{
		{"Tags[", "fn main()\n  t = ▮Tags[\"a\"]\n  io.inspect(t)\nend\n", []string{"```nomi\nTags\n```", "a `Set<String>`", "Tags of a post."}, nil},
		{"the name of Tags[", "fn main()\n  t = Ta▮gs[\"a\"]\n  io.inspect(t)\nend\n", []string{"```nomi\nTags\n```", "a `Set<String>`"}, nil},
		{"the ] of Tags[", "fn main()\n  t = Tags[\"a\"▮]\n  io.inspect(t)\nend\n", []string{"```nomi\nTags\n```", "a `Set<String>`"}, nil},
		{"the [ of Path[", "fn main()\n  p = Path▮[1, 2]\n  io.inspect(p)\nend\n", []string{"```nomi\nPath\n```", "a `Vector<Int>`", "A walk."}, nil},
		{"Kvs{", "fn main()\n  k = ▮Kvs{\"a\" => 1}\n  io.inspect(k)\nend\n", []string{"```nomi\nKvs\n```", "a `Map<String, Int>`", "Settings by name."}, nil},
		{"Pair(", "fn main()\n  p = ▮Pair(1, 2)\n  io.inspect(p)\nend\n", []string{"```nomi\ntype Pair (Int, Int) end\n```", "Two of a kind."}, nil},
	})
}

// A pattern's head and closing bracket say what the pattern matches and
// what its names are; `..rest` answers as rest does, and a bare `..`
// shows nothing.
func TestHover_ShapePatterns(t *testing.T) {
	set := "fn f(s: Set<String>) -> Int\n  case s\n    %s -> 1\n    _ -> 0\n  end\nend\n"
	at := func(form, pattern string) string { return strings.Replace(form, "%s", pattern, 1) }
	setWant := "set pattern: matches a `Set<String>` containing `\"admin\"`; `rest` is `Set<String>`"
	vec := "fn f(v: Vector<Int>) -> Int\n  case v\n    %s -> 1\n    _ -> 0\n  end\nend\n"
	vecWant := "vector pattern: matches a `Vector<Int>` of at least 1 element; `first` is `Int`, `rest` is `Vector<Int>`"
	runShapeHoverCases(t, shapeHoverDecls, []shapeHoverCase{
		{"the [ of a set pattern", at(set, "▮[\"admin\", ..rest]"), []string{setWant}, nil},
		{"the ] of a set pattern", at(set, "[\"admin\", ..rest▮]"), []string{setWant}, nil},
		{"the .. of ..rest", at(set, "[\"admin\", ▮..rest]"), []string{"```nomi\nrest: Set<String>\n```"}, []string{"items"}},
		{"rest itself", at(set, "[\"admin\", ..▮rest]"), []string{"```nomi\nrest: Set<String>\n```"}, []string{"items"}},
		{"a bare .. shows nothing", at(set, "[\"admin\", ▮..]"), nil, nil},
		{"an element is unchanged", at(set, "[▮\"admin\", ..rest]"), nil, []string{"set pattern"}},
		{"a set pattern without a spread", at(set, "▮[\"a\", \"b\"]"), []string{"set pattern: matches a `Set<String>` holding exactly `\"a\"`, `\"b\"`"}, nil},
		{"the [ of a vector pattern", at(vec, "▮[first, ..rest]"), []string{vecWant}, nil},
		{"the ] of a vector pattern", at(vec, "[first, ..rest▮]"), []string{vecWant}, nil},
		{"the .. of a vector rest", at(vec, "[first, ▮..rest]"), []string{"```nomi\nrest: Vector<Int>\n```"}, nil},
		{"an exact vector pattern", at(vec, "▮[a, b]"), []string{"vector pattern: matches a `Vector<Int>` of exactly 2 elements; `a` is `Int`, `b` is `Int`"}, nil},
		{"a map pattern", "fn f(m: Map<String, Int>) -> Int\n  case m\n    ▮{\"a\" => v} -> v\n    _ -> 0\n  end\nend\n", []string{"map pattern: matches a `Map<String, Int>` with the key `\"a\"`; `v` is `Int`"}, nil},
		{"a struct pattern", "fn f(p: Point) -> Int\n  case p\n    ▮Point{x:, y:} -> x + y\n  end\nend\n", []string{"struct pattern: matches a `Point`; `x` is `Int`, `y` is `Int`"}, nil},
		{"a struct pattern's closing brace on its own line", "fn f(p: Point) -> Int\n  case p\n    Point{\n      x:,\n      y:,\n    ▮} -> x + y\n  end\nend\n", []string{"struct pattern: matches a `Point`"}, nil},
		{"a variant struct pattern", "fn f(s: Shape) -> Float\n  case s\n    .Circle▮{radius:} -> radius\n    _ -> 0.0\n  end\nend\n", []string{"struct pattern: matches `Shape.Circle`; `radius` is `Float`"}, nil},
		{"a tuple pattern", "fn f(p: (Int, String)) -> Int\n  case p\n    ▮(n, _) -> n\n  end\nend\n", []string{"tuple pattern: matches a `(Int, String)`; `n` is `Int`"}, nil},
		{"a named set pattern", "fn f(t: Tags) -> Int\n  case t\n    ▮Tags[\"a\", ..] -> 1\n    _ -> 0\n  end\nend\n", []string{"set pattern: matches a `Tags` containing `\"a\"`"}, nil},
	})
}

// The `..` of a struct update or of a collection literal's spread says what
// the spread puts into the literal and the type it spreads; the head after
// it answers as its symbol.
// oldLink is the link the hover of an `old` ends with: the keyword's page.
const oldLink = "\n\nMore in the [tour](https://nomi-lang.org/structs-enums-distinct/#updating-a-struct)"

func TestHover_LiteralSpreads(t *testing.T) {
	decls := shapeHoverDecls + "struct User\n  name: String\n  age: Int\nend\n\nstruct Home\n  owner: User\n  rooms: Int\nend\n\n"
	alice := "fn main()\n  alice = User{name: \"Alice\", age: 30}\n  %s\n  io.inspect(older)\nend\n"
	in := func(form, line string) string { return strings.Replace(form, "%s", line, 1) }
	update := "struct update: `..alice` copies every field of `alice`, a `User`, into the new `User`; the field written after it (`age`) replaces that one"
	cases := []struct {
		name, body, want string
	}{
		{"the first . of a struct update", in(alice, "older = {▮..alice, age: 31}"), update},
		{"the second . of a struct update", in(alice, "older = {.▮.alice, age: 31}"), update},
		{"a struct update under dbg", in(alice, "older = alice\n  dbg {▮..alice, age: 31, name: \"Al\"}"),
			"struct update: `..alice` copies every field of `alice`, a `User`, into the new `User`; the fields written after it (`age`, `name`) replace those"},
		{"a bare .. in a nested struct update", "fn main()\n  h = Home{owner: User{name: \"A\", age: 1}, rooms: 2}\n  older = {..h, owner: {▮.., age: 2}}\n  io.inspect(older)\nend\n",
			"struct update: `..` copies every field of the value this literal updates, a `User`, into the new `User`; the field written after it (`age`) replaces that one"},
		{"a list spread", "fn main()\n  xs = [1, 2]\n  older = [▮..xs, 1]\n  io.inspect(older)\nend\n",
			"list spread: `..xs` puts every element of `xs`, a `List<Int>`, here, in order"},
		{"a vector spread", "fn main()\n  v = Vector[1, 2]\n  older = Vector[.▮.v, 3]\n  io.inspect(older)\nend\n",
			"vector spread: `..v` puts every element of `v`, a `Vector<Int>`, here, in order"},
		{"a set spread", "fn main()\n  s = Set[\"a\"]\n  older = Set[▮..s, \"b\"]\n  io.inspect(older)\nend\n",
			"set spread: `..s` puts every member of `s`, a `Set<String>`, here"},
		{"a map spread", "fn main()\n  m = {\"a\" => 1}\n  older = {▮..m, \"b\" => 2}\n  io.inspect(older)\nend\n",
			"map spread: `..m` puts every entry of `m`, a `Map<String, Int>`, here; a later key replaces an earlier one"},
		{"a spread of a call", "fn main()\n  older = [▮..0..3, 9]\n  io.inspect(older)\nend\n",
			"list spread: `..` puts every element of the value after it, a `Range<Int>`, here, in order"},
		{"an old", in(alice, "older = {..alice, age: ▮old + 1}"), "the current value of `alice.age`, a `Int`" + oldLink},
		{"an old's last letter", in(alice, "older = {..alice, age: ol▮d + 1}"), "the current value of `alice.age`, a `Int`" + oldLink},
		{"an old in a nested update", "fn main()\n  h = Home{owner: User{name: \"A\", age: 1}, rooms: 2}\n  older = {..h, owner: {.., name: String.trim(▮old)}}\n  io.inspect(older)\nend\n",
			"the current value of `h.owner.name`, a `String`" + oldLink},
		{"an old in a lambda", in(alice, "older = {..alice, name: Some(\"x\") |> Option.map(fn s -> s + ▮old) |> Option.with_default(\"\")}"),
			"the current value of `alice.name`, a `String`" + oldLink},
		{"an old at a map key", "fn main()\n  m = {\"a\" => [1]}\n  older = {..m, \"a\" => ▮old + [2]}\n  io.inspect(older)\nend\n",
			"the current value of the key `\"a\"` of `m`, a `List<Int>`" + oldLink},
		{"an old in a Struct.update patch", in(alice, "older = Struct.update(alice, {age: ▮old + 1})"), "the current value of `age`, a `Int`" + oldLink},
		{"an old under a base that is a call", "fn main()\n  older = {..User{name: \"A\", age: 1}, age: ▮old + 1}\n  io.inspect(older)\nend\n",
			"the current value of `age`, a `Int`" + oldLink},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := hoverText(t, "shape", decls+tc.body); got != tc.want {
				t.Errorf("hover =\n%q\nwant\n%q", got, tc.want)
			}
		})
	}
	runShapeHoverCases(t, decls, []shapeHoverCase{
		{"a struct update's head is its symbol", in(alice, "older = {..▮alice, age: 31}"), []string{"alice: User"}, []string{"struct update"}},
		{"a list spread's head is its symbol", "fn main()\n  xs = [1, 2]\n  older = [..▮xs, 1]\n  io.inspect(older)\nend\n", []string{"xs: List<Int>"}, []string{"list spread"}},
		{"a struct update's brace is the literal", in(alice, "older = ▮{..alice, age: 31}"), []string{"```nomi\nUser\n```"}, []string{"struct update"}},
	})
}
