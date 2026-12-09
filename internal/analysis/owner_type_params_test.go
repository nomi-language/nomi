package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// A function of an inherent block on a generic owner whose signature does
// not name the block's `T` is compiled without it, so its body cannot name
// it: in an annotation, a lambda parameter, a turbofish or a `T.member`
// qualifier. Each is one error at the use, naming the owner and the
// function, with the help that fixes it.
func TestOwnerTypeParam_UseInBodyOfFunctionThatDoesNotDetermineIt_Rejected(t *testing.T) {
	errs := checkWithStdlib(`
struct Box<T>
  v: T

  fn ann() -> Int
    xs: List<T> = []
    Iter.count(xs)
  end
  fn lam() -> Int
    f = fn x: T -> x
    Iter.count([f])
  end
  fn turbo() -> Int
    Iter.repeat<T>(todo) |> Iter.take(0) |> Iter.count()
  end
  fn qual() -> String
    T.to_string(todo)
  end
end

pub interface Src<T>
  fn get(s: self) -> T
end

impl Src<T>
  pub fn seven() -> Int
    _f = fn x: T -> x
    7
  end
end
`)
	var got []string
	for _, e := range errs {
		if strings.Contains(e.Message, "not locally determined") {
			// The annotation's own cascade: the binding has no type.
			continue
		}
		got = append(got, fmt.Sprintf("%d:%d %s | %s", e.Line, e.Col, e.Message, strings.Join(e.Hints, "; ")))
	}
	help := func(fn string) string {
		return fmt.Sprintf("use `T` in the signature of `%s`, or declare the function's own type parameter (`fn %s<T>(...)`)", fn, fn)
	}
	want := []string{
		"6:14 `T` is `Box`'s type parameter, and `ann`'s signature does not determine it | " + help("ann"),
		"10:15 `T` is `Box`'s type parameter, and `lam`'s signature does not determine it | " + help("lam"),
		"14:17 `T` is `Box`'s type parameter, and `turbo`'s signature does not determine it | " + help("turbo"),
		"17:5 `T` is `Box`'s type parameter, and `qual`'s signature does not determine it | " + help("qual"),
		"27:16 `T` is `Src`'s type parameter, and `seven`'s signature does not determine it | " + help("seven"),
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("errors:\n%s\nwant:\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// The shapes std's `impl Iter<T>` uses check clean on a user owner: a
// function that names the block's `T`, one that redeclares `T` (its own
// shadows the block's, and its body names its own), one with no type
// parameter at all, and one with its own differently named parameters.
func TestOwnerTypeParam_IterShapes_Accepted(t *testing.T) {
	errs := checkWithStdlib(`
pub interface Seq<T>
  fn each_while?(collection: self, yield: (T) -> Bool) -> Bool
end

impl Seq<T>
  pub fn find<T>(source: List<T>, f: (T) -> Bool) -> Option<T>
    out: List<T> = Iter.filter(source, f) |> Iter.to_list()
    List.first(out)
  end
  pub fn from(start: Int) -> List<Int>
    [start, start + 1]
  end
  pub fn to_map<K, V>(pairs: List<(K, V)>) -> Map<K, V>
    Iter.to_map(pairs)
  end
  pub fn flatten<U>(source: List<List<U>>) -> List<U>
    Iter.flat_map(source, fn inner: List<U> -> inner) |> Iter.to_list()
  end
end

struct Box<T>
  v: T

  fn get(b: Box<T>) -> T
    v: T = b.v
    v
  end
  fn seven() -> Int
      7
  end
end

fn main()
  _ = Seq.find([1, 2], fn x -> x > 1)
  _ = Seq.from(3)
  _ = Seq.to_map([("a", 1)])
  _ = Seq.flatten([[1], [2]])
  _ = Box.get(Box{v: 1})
  _ = Box.seven()
  _ = Iter.from(3)
  _ = Iter.repeat(1)
end
`)
	if len(errs) != 0 {
		var got []string
		for _, e := range errs {
			got = append(got, fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message))
		}
		t.Fatalf("want no errors, got:\n%s", strings.Join(got, "\n"))
	}
}

// An impl block of a generic interface or type names its parameters:
// `impl Seq` for `interface Seq<T>`, and `impl Display for Pair` for
// `struct Pair<A, B>`, are the arity error at the receiver, with the header
// to write instead.
func TestImplReceiver_GenericTypeWithoutItsParameters_Rejected(t *testing.T) {
	errs := checkWithStdlib(`
interface Seq<T>
  fn each_while?(collection: self, yield: (T) -> Bool) -> Bool
end

struct Pair<A, B>
  a: A
  b: B
end

impl Seq
  fn f(x: Int) -> Int
      x
  end
end

impl Display for Pair
  fn to_string(_p: Pair<Int, Int>) -> String
      "pair"
  end
end
`)
	var got []string
	for _, e := range errs {
		got = append(got, fmt.Sprintf("%d:%d %s | %s", e.Line, e.Col, e.Message, strings.Join(e.Hints, "; ")))
	}
	want := []string{
		"11:6 `Seq` expects 1 type argument, got 0 | an impl block of a generic type names its type parameters: write `impl Seq<T>`",
		"17:18 `Pair` expects 2 type arguments, got 0 | an impl block of a generic type names its type parameters: write `impl Display for Pair<A, B>`",
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("errors:\n%s\nwant:\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// ImplFuncBlockParams answers which of a block's parameters each of its
// functions is generic over, as the checker resolves the body: in an
// inherent block those the signature names (none for `try_all<U, E>`, the
// shape of std/tasks' `Task.try_await_all` in `impl Task<T>`, and the
// function's own for `own<T>`), and in an interface impl block every one.
func TestOwnerTypeParam_ImplFuncBlockParams(t *testing.T) {
	src := `
struct Box<T>
  v: T

  fn get(b: Box<T>) -> T
    b.v
  end
  fn try_all<U, E>(rs: List<Result<U, E>>) -> Int
    Iter.count(rs)
  end
  fn own<T>(x: T) -> T
    x
  end
end

interface Size
  fn size() -> Int
end

impl Size for Box<T>
  fn size() -> Int
    1
  end
end
`
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(src))
	nodes = ast.LowerTypeBodies(nodes)
	lib := loadStd()
	fa := analysis.BuildFileWithStdlib(nodes, lib.Primitives, lib.Modules, "", nil)
	analysis.AttachStdlibProjectImpls(fa, lib.Files)
	if errs := append(analysis.BuildTypes(fa, nodes), analysis.CheckTypes(fa, nodes)...); len(errs) != 0 {
		t.Fatalf("the source does not check: %v", errs)
	}
	got := map[string][]string{}
	for _, n := range nodes {
		ib, ok := n.(*ast.ImplBlock)
		if !ok {
			continue
		}
		for _, item := range ib.Items {
			if fd, ok := item.(*ast.FuncDef); ok {
				got[fd.Name] = analysis.ImplFuncBlockParams(fa, fd, ib, []string{"T"})
			}
		}
	}
	want := map[string][]string{
		"get":     {"T"},
		"try_all": nil,
		"own":     {"T"},
		"size":    {"T"},
	}
	if fmt.Sprint(got) != fmt.Sprint(want) {
		t.Fatalf("block parameters each function is generic over:\n got %v\nwant %v", got, want)
	}
}
