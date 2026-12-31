package analysis_test

import (
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// A generic interface implemented for one receiver at several type
// arguments: the checker's selection, ambiguity, overlap, duplicate and
// orphan rules (impl_selection.go, impl_coherence.go).

// holdsBox is a user interface with three instantiations for one user type.
const holdsBox = `
pub interface Holds<T>
    fn holds?(b: self, x: T) -> Bool
end

pub enum Color
    Red
    Green
end

pub struct Box
    n: Int
    s: String
end

impl Holds<Int> for Box
    fn holds?(b: Box, x: Int) -> Bool
        b.n == x
    end
end

impl Holds<String> for Box
    fn holds?(b: Box, x: String) -> Bool
        b.s == x
    end
end

impl Holds<Color> for Box
    fn holds?(b: Box, x: Color) -> Bool
        b.n == 0 and x == .Red
    end
end

fn via?<C, T>(c: C, x: T) -> Bool where C: Holds<T>
    C.holds?(c, x)
end
`

// errorsBesidesUnused drops the unused-binding diagnostics a fixture's
// helpers draw.
func errorsBesidesUnused(errs []analysis.TypeError) []analysis.TypeError {
	var out []analysis.TypeError
	for _, e := range errs {
		if e.Code != analysis.UnusedBindingCode {
			out = append(out, e)
		}
	}
	return out
}

func expectSelectionClean(t *testing.T, errs []analysis.TypeError) {
	t.Helper()
	for _, e := range errorsBesidesUnused(errs) {
		t.Errorf("unexpected diagnostic at %d:%d: %s", e.Line, e.Col, e.Message)
	}
}

// expectOnly requires the fixture to be rejected, every diagnostic to hold
// want, and at least one to: a program that starts being accepted fails.
func expectRejected(t *testing.T, errs []analysis.TypeError, want ...string) {
	t.Helper()
	errs = errorsBesidesUnused(errs)
	if len(errs) == 0 {
		t.Fatalf("the program was accepted; want an error containing %q", want)
	}
	for _, w := range want {
		assertErrorContains(t, errs, w)
	}
}

func TestImplSelection_EveryCallFormChoosesByTheArgument(t *testing.T) {
	errs := buildProjectExpectingErrors(t, holdsBox+`
fn main()
    b = Box{n: 1, s: "a"}
    direct: Bool = Box.holds?(b, 1)
    qualified: Bool = Holds.holds?(b, "a")
    variant: Bool = Box.holds?(b, Color.Red)
    piped: Bool = b |> Box.holds?("b")
    bounded: Bool = via?(b, 2)
    partial: (String) -> Bool = fn x -> Holds.holds?(b, x)
    _ok = direct and qualified and not variant and not piped and not bounded and not partial("z")
end
`, nil)
	expectSelectionClean(t, errs)
}

func TestImplSelection_TwoInstantiationsAndAnOperator(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `
pub type Meters Int end
pub type Feet Int end

fn meters(m: Meters) -> Int
    Meters(n) = m
    n
end

impl Add<Meters, Meters> for Meters
    fn add(lhs: Meters, rhs: Meters) -> Meters
        Meters(meters(lhs) + meters(rhs))
    end
end

impl Add<Feet, Meters> for Meters
    fn add(lhs: Meters, rhs: Feet) -> Meters
        Feet(f) = rhs
        Meters(meters(lhs) + f)
    end
end

fn main()
    a = Meters(1) + Meters(2)
    b = Meters(1) + Feet(3)
    c = Add.add(Meters(1), Feet(3))
    _ok = meters(a) + meters(b) + meters(c) == 11
end
`, nil)
	expectSelectionClean(t, errs)
}

func TestImplSelection_AnUndeterminedArgumentIsAnError(t *testing.T) {
	for name, call := range map[string]string{
		"variant": "Box.holds?(b, .Red)",
		"lambda":  "fn x -> Holds.holds?(b, x)",
	} {
		t.Run(name, func(t *testing.T) {
			errs := buildProjectExpectingErrors(t, holdsBox+`
fn main()
    b = Box{n: 1, s: "a"}
    _x = `+call+`
end
`, nil)
			expectRejected(t, errs, "`Holds.holds?` for `Box` has impls at `Int`, `String` and `Color`; the argument's type does not choose one: annotate it")
		})
	}
}

func TestImplSelection_NoImplTakesTheArgument(t *testing.T) {
	errs := buildProjectExpectingErrors(t, holdsBox+`
fn main()
    b = Box{n: 1, s: "a"}
    _x = Box.holds?(b, 1.5)
end
`, nil)
	expectRejected(t, errs, "`Holds.holds?` for `Box` has impls at `Int`, `String` and `Color`, and none takes `Float`")
}

func TestImplSelection_ABoundTheCallLeavesOpenIsAnError(t *testing.T) {
	errs := buildProjectExpectingErrors(t, holdsBox+`
fn main()
    b = Box{n: 1, s: "a"}
    _x = via?(b, .Red)
end
`, nil)
	expectRejected(t, errs, "`Box` implements `Holds` at `Int`, `String` and `Color`, and the call's arguments do not choose one")
}

// A type argument no parameter names is chosen by the expected type, as a
// generic call's result-only type parameter is.
func TestImplSelection_TheExpectedTypeChoosesAResultOnlyArgument(t *testing.T) {
	const factory = `
pub interface Make<T>
    fn make(seed: self) -> T
end

pub struct Factory
    n: Int
end

impl Make<Int> for Factory
    fn make(seed: Factory) -> Int
        seed.n
    end
end

impl Make<String> for Factory
    fn make(seed: Factory) -> String
        Int.to_string(seed.n)
    end
end

fn made<C, T>(c: C) -> T where C: Make<T>
    C.make(c)
end
`
	t.Run("annotated", func(t *testing.T) {
		errs := buildProjectExpectingErrors(t, factory+`
fn main()
    f = Factory{n: 7}
    i: Int = Factory.make(f)
    s: String = Make.make(f)
    j: Int = made(f)
    _ok = i + j == 14 and s == "7"
end
`, nil)
		expectSelectionClean(t, errs)
	})
	t.Run("unannotated", func(t *testing.T) {
		errs := buildProjectExpectingErrors(t, factory+`
fn main()
    _x = Factory.make(Factory{n: 7})
end
`, nil)
		expectRejected(t, errs, "`Make.make` for `Factory` has impls at `Int` and `String`; only the result's type tells them apart, and nothing here expects one: annotate the result")
	})
	t.Run("operator", func(t *testing.T) {
		errs := buildProjectExpectingErrors(t, `
pub type Day Int end
pub type Days Int end

fn day(d: Day) -> Int
    Day(n) = d
    n
end

impl Add<Days, Day> for Day
    fn add(lhs: Day, rhs: Days) -> Day
        Days(n) = rhs
        Day(day(lhs) + n)
    end
end

impl Add<Days, Days> for Day
    fn add(lhs: Day, rhs: Days) -> Days
        Days(n) = rhs
        Days(day(lhs) + n)
    end
end

fn main()
    later: Day = Day(1) + Days(2)
    gap: Days = Day(1) + Days(2)
    _x = Day(1) + Days(2)
end
`, nil)
		expectRejected(t, errs, "`Add.add` for `Day` has impls at `Days, Day` and `Days, Days`; only the result's type tells them apart")
		if n := len(errorsBesidesUnused(errs)); n != 1 {
			t.Errorf("want only the unannotated sum rejected, got %d errors: %v", n, errs)
		}
	})
}

func TestImplSelection_AGenericImplBesideAConcreteOneOverlaps(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `
pub interface Holds<T>
    fn holds?(b: self, x: T) -> Bool
end

pub struct Wrap<T>
    v: T
end

impl Holds<T> for Wrap<T> where T: Equatable
    fn holds?(b: Wrap<T>, x: T) -> Bool
        b.v == x
    end
end

impl Holds<Int> for Wrap<T>
    fn holds?(b: Wrap<T>, x: Int) -> Bool
        x == 0
    end
end

fn main() end
`, nil)
	expectRejected(t, errs, "overlapping impls: `Holds<T>` for `Wrap` is generic in its type arguments, so it covers `Holds<Int>`, which `Wrap` also implements")
}

func TestImplSelection_TheSameArgumentsTwiceAreADuplicate(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `
pub interface Holds<T>
    fn holds?(b: self, x: T) -> Bool
end

pub struct Box
    n: Int
end

impl Holds<Int> for Box
    fn holds?(b: Box, x: Int) -> Bool
        b.n == x
    end
end

impl Holds<Int> for Box
    fn holds?(b: Box, x: Int) -> Bool
        b.n != x
    end
end

fn main() end
`, nil)
	expectRejected(t, errs, "duplicate impl: `Holds<Int>` is implemented for `Box`", "once at each set of type arguments")
}

func TestImplSelection_SeveralImplsEachWriteTheirArguments(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `
pub interface Holds<T>
    fn holds?(b: self, x: T) -> Bool
end

pub struct Box
    n: Int
end

impl Holds for Box
    fn holds?(b: Box, x: Int) -> Bool
        b.n == x
    end
end

impl Holds<String> for Box
    fn holds?(b: Box, x: String) -> Bool
        x == ""
    end
end

fn main() end
`, nil)
	expectRejected(t, errs, "`Box` implements `Holds` more than once, so each impl writes its type arguments in its header", "write `impl Holds<Int> for Box`")
}

// The orphan rule holds each instantiation to what it held an impl to: the
// interface or the receiver is the program's own. A type argument the
// program declares is neither.
func TestImplSelection_OrphanRulePerInstantiation(t *testing.T) {
	t.Run("own interface at a std receiver", func(t *testing.T) {
		errs := buildProjectExpectingErrors(t, `
pub interface Holds<T>
    fn holds?(b: self, x: T) -> Bool
end

impl Holds<Int> for String
    fn holds?(b: String, x: Int) -> Bool
        String.length(b) == x
    end
end

impl Holds<Bool> for String
    fn holds?(b: String, x: Bool) -> Bool
        x
    end
end

fn main()
    _ok = String.holds?("ab", 2) and Holds.holds?("", True)
end
`, nil)
		expectSelectionClean(t, errs)
	})
	t.Run("std interface at a std receiver and a std type argument", func(t *testing.T) {
		// The orphan rule is a module's, so the program is a module on disk.
		// A type argument the module declares would admit the impl
		// (orphan_type_args_test.go); a std one does not.
		root := t.TempDir()
		files := map[string]string{
			"nomi.toml": "[package]\nname = \"tags\"\nentry_points = [\"main\"]\n",
			"go.mod":    "module tags\n\ngo 1.27.0\n",
			"main.nomi": `
impl Contains<Int> for String
    fn contains?(c: String, x: Int) -> Bool
        String.contains?(c, Int.to_string(x))
    end
end

fn main() end
`,
		}
		for name, text := range files {
			if err := os.WriteFile(filepath.Join(root, name), []byte(text), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		entry, _ := parser.ParseWithRecovery(lexAt(filepath.Join(root, "main.nomi"), files["main.nomi"]))
		loader := func(projectRoot string, modulePath []string) ([]ast.Node, error) {
			data, err := os.ReadFile(filepath.Join(projectRoot, filepath.Join(modulePath...)) + ".nomi")
			if err != nil {
				return nil, err
			}
			nodes, _ := parser.ParseWithRecovery(lexer.Lex(string(data)))
			nodes = ast.LowerTypeBodies(nodes)
			return nodes, nil
		}
		lib := loadStd()
		fa, _, _ := analysis.BuildProjectWithCache(entry, lib.Primitives, lib.Modules, lib.Files, root, loader)
		if fa == nil {
			t.Fatal("no analysis")
		}
		expectRejected(t, entryErrors(fa), "orphan impl: `Contains`", "String")
	})
}

func TestImplSelection_AnArgumentFromAnotherFile(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `
import shapes.{Circle, Square}

pub interface Fits<T>
    fn fits?(b: self, x: T) -> Bool
end

pub struct Hole
    size: Int
end

impl Fits<Circle> for Hole
    fn fits?(b: Hole, x: Circle) -> Bool
        x.r * 2 <= b.size
    end
end

impl Fits<Square> for Hole
    fn fits?(b: Hole, x: Square) -> Bool
        x.side <= b.size
    end
end

fn main()
    h = Hole{size: 4}
    _ok = Hole.fits?(h, Circle{r: 2}) and not Fits.fits?(h, Square{side: 5})
end
`, map[string]string{"shapes": `
pub struct Circle
    r: Int
end

pub struct Square
    side: Int
end
`})
	expectSelectionClean(t, errs)
}

// A value held as an instantiation of a generic interface takes any type
// implementing that instantiation, and a type implementing two takes either.
func TestImplSelection_AValueHeldAsAnInstantiation(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `
pub interface Gets<T>
    fn got(h: self) -> T
end

pub struct Bag
    s: String
    n: Int
end

impl Gets<String> for Bag
    fn got(h: Bag) -> String
        h.s
    end
end

impl Gets<Int> for Bag
    fn got(h: Bag) -> Int
        h.n
    end
end

fn text(h: Gets<String>) -> String
    Gets.got(h)
end

fn main()
    b = Bag{s: "a", n: 1}
    numbers: List<Gets<Int>> = [b]
    _ok = text(b) == "a" and Iter.count(numbers) == 1
end
`, nil)
	expectSelectionClean(t, errs)
}

// circleShape is `From` at a struct and at the enum that embeds it, for one
// error type: two instantiations, which coherence tells apart
// (TypesIdentical), and so does each call that chooses among them.
const circleShape = `
struct Circle
    radius: Int
end

enum Shape
    embeds Circle
    Point
end

enum Failure
    FromCircle Circle
    FromShape Shape
end

impl From<Circle> for Failure
    fn from(e: Circle) -> Failure
        Failure.FromCircle(e)
    end
end

impl From<Shape> for Failure
    fn from(e: Shape) -> Failure
        Failure.FromShape(e)
    end
end

fn fail_circle() -> Result<Int, Circle>
    Err(Circle{radius: 2})
end

fn fail_shape() -> Result<Int, Shape>
    Err(Shape.Point)
end
`

// Each call form takes the impl at its argument's own type. A Circle fits
// both impls, since it converts to a Shape; it takes From<Circle>, the more
// specific (mostSpecificImpl). The two impls were one candidate, and every
// call was refused when it was built.
func TestImplSelection_AnEmbeddedTypeAndItsEnumEachTakeTheirOwnImpl(t *testing.T) {
	errs := buildProjectExpectingErrors(t, circleShape+`
fn via_circle() -> Result<Int, Failure>
    n = try fail_circle()
    Ok(n)
end

fn via_shape() -> Result<Int, Failure>
    n = try fail_shape()
    Ok(n)
end

fn convert<T>(s: Shape) -> T where T: From<Shape>
    T.from(s)
end

fn main()
    c = Circle{radius: 1}
    s: Shape = Shape.Point
    _a: Failure = From.from(c)
    _b: Failure = From.from(s)
    _c = Failure.from(c)
    _d = Failure.from(s)
    _e: Failure = c |> From.from()
    _f = s |> Failure.from()
    _g = via_circle()
    _h = via_shape()
    _i: Failure = convert(s)
end
`, nil)
	expectSelectionClean(t, errs)
}

// A Shape may hold another variant, so it is not a Circle: with only
// `impl From<Circle>`, a `?` on a Shape error is the mismatch, and the help
// wraps it in no variant whose payload is a Circle.
func TestImplSelection_AnEnumDoesNotTakeItsEmbeddedTypesImpl(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `
struct Circle
    radius: Int
end

enum Shape
    embeds Circle
    Point
end

enum Failure
    FromCircle Circle
end

impl From<Circle> for Failure
    fn from(e: Circle) -> Failure
        Failure.FromCircle(e)
    end
end

fn fail_shape() -> Result<Int, Shape>
    Err(Shape.Point)
end

fn via_shape() -> Result<Int, Failure>
    n = try fail_shape()
    Ok(n)
end

fn main()
    _ = via_shape()
end
`, nil)
	expectRejected(t, errs, "`try` error type mismatch: expected Failure, got Shape")
	for _, e := range errs {
		if strings.Contains(diagText(e), "Failure.FromCircle") {
			t.Errorf("the help wraps a Shape in a Circle's variant: %s", diagText(e))
		}
	}
}

// failureFromA is an error type that converts from a.Error, one of two
// libraries' errors that are each called `Error`.
const failureFromA = `import
    a
    b
end

enum Failure
    A a.Error
    B b.Error
end

impl From<a.Error> for Failure
    fn from(e: a.Error) -> Failure
        Failure.A(e)
    end
end

fn fail_b() -> Result<Int, b.Error>
    Err(b.Error{code: 7})
end
`

// A message that names a type beside another that prints the same names
// each by its file (distinctTypeTexts). These printed `From<Error>` for both.
func TestImplSelection_TypesThatPrintAlikeAreNamedByTheirFiles(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"a `?` beside the impl the boundary has",
			"fn via_b() -> Result<Int, Failure>\n    n = try fail_b()\n    Ok(n)\nend\n\nfn main()\n    _ = via_b()\nend\n",
			"`try` error type mismatch: expected Failure, got b.Error (the enclosing function returns Result<Int, Failure>); write `impl From<b.Error> for Failure` and the `try` converts the error"},
		{"a bound beside the impl the type has",
			"fn convert<T>(e: b.Error) -> T where T: From<b.Error>\n    T.from(e)\nend\n\nfn main()\n    f: Failure = convert(b.Error{code: 7})\n    _ = f\nend\n",
			"Failure does not implement From<b.Error> (required by `where T: From<b.Error>`)\nhelp: `Failure` implements `From<a.Error>`"},
		{"the impls a call chooses among",
			"impl From<b.Error> for Failure\n    fn from(e: b.Error) -> Failure\n        Failure.B(e)\n    end\nend\n\nfn main()\n    f = Failure.from(3)\n    _ = f\nend\n",
			"`From.from` for `Failure` has impls at `a.Error` and `b.Error`, and none takes `Int`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := buildProjectExpectingErrors(t, failureFromA+"\n"+tc.src, twoErrors)
			expectRejected(t, errs, tc.want)
		})
	}
}

// The argument none of the impls takes is rendered with the candidates, so
// a third file's `Error` is named by its file too.
func TestImplSelection_AnArgumentNoImplTakesIsNamedBesideTheCandidates(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `import
    a
    b
    c
end

enum Failure
    A a.Error
    B b.Error
end

impl From<a.Error> for Failure
    fn from(e: a.Error) -> Failure
        Failure.A(e)
    end
end

impl From<b.Error> for Failure
    fn from(e: b.Error) -> Failure
        Failure.B(e)
    end
end

fn main()
    f = Failure.from(c.Error{ok: True})
    _ = f
end
`, map[string]string{
		"a": twoErrors["a"],
		"b": twoErrors["b"],
		"c": "pub struct Error\n    ok: Bool\nend\n",
	})
	expectRejected(t, errs, "`From.from` for `Failure` has impls at `a.Error` and `b.Error`, and none takes `c.Error`")
}

// libRun is a library whose `run` requires `E: From<Error>` of the error
// type its body fails with, `Error` being the library's own. With
// withImpl, the library's Error converts from itself.
func libRun(withImpl bool) string {
	src := "pub enum Error\n    Closed\nend\n\n"
	if withImpl {
		src += "impl From<Error> for Error\n    fn from(e: Error) -> Error\n        e\n    end\nend\n\n"
	}
	return src + `pub fn fails() -> Result<Int, Error>
    Err(Error.Closed)
end

pub fn run<T, E>(body: () -> Result<T, E>) -> Result<T, E> where E: From<Error>
    body()
end
`
}

// A bound is met by the impl of its type's own declaration. The impls are
// keyed by the receiver's name, and the program's `impl From<lib.Error> for
// Error` was taken as lib.Error's, whose receiver it is not, so the call was
// refused with `Error does not implement From<Error>`.
func TestImplSelection_ABoundIsMetByItsTypesOwnImplBesideASameNamedTypes(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `import
    lib
end

enum Error
    Lib lib.Error
end

impl From<lib.Error> for Error
    fn from(e: lib.Error) -> Error
        Error.Lib(e)
    end
end

fn main()
    answer: Result<Int, lib.Error> = lib.run(fn ->
        n = try lib.fails()
        Ok(n)
    end)
    _ = answer
end
`, map[string]string{"lib": libRun(true)})
	expectSelectionClean(t, errs)
}

// A bound a type does not meet, beside another type of its name, names each
// by its file: the type, the interface it lacks and the bound. The entry
// here has no file name, so its file is named OriginEntry (`main.Error` in
// `nomi check`).
func TestImplSelection_AnUnmetBoundNamesSameNamedTypesByTheirFiles(t *testing.T) {
	for _, tc := range []struct {
		name, lib, entry string
		args             []string
	}{
		{"the library's type, beside the program's impl", libRun(false), `import
    lib
end

enum Error
    Lib lib.Error
end

impl From<lib.Error> for Error
    fn from(e: lib.Error) -> Error
        Error.Lib(e)
    end
end

fn main()
    answer: Result<Int, lib.Error> = lib.run(fn ->
        n = try lib.fails()
        Ok(n)
    end)
    _ = answer
end
`, []string{"lib.Error", "From<lib.Error>", "E", "From<lib.Error>"}},
		{"the program's type, beside the library's impl", libRun(true), `import
    lib
end

enum Error
    Mine
end

fn mine() -> Result<Int, Error>
    Err(Error.Mine)
end

fn main()
    answer = lib.run(fn ->
        n = try mine()
        Ok(n)
    end)
    _ = answer
end
`, []string{analysis.OriginEntry + ".Error", "From<lib.Error>", "E", "From<lib.Error>"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := errorsBesidesUnused(buildProjectExpectingErrors(t, tc.entry, map[string]string{"lib": tc.lib}))
			if len(errs) == 0 {
				t.Fatalf("the program was accepted; want an %s error with %q", analysis.UnmetBoundCode, tc.args)
			}
			for _, e := range errs {
				if e.Code != analysis.UnmetBoundCode {
					t.Errorf("unexpected diagnostic at %d:%d: %s", e.Line, e.Col, diagText(e))
					continue
				}
				if !slices.Equal(e.Args, tc.args) {
					t.Errorf("the error names %q, want %q", e.Args, tc.args)
				}
			}
		})
	}
}
