package analysis

import (
	"slices"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// A generic alias is its target with the arguments written in: values of
// the target fill it and it fills the target, at every argument.
func TestCheck_GenericTypeAlias(t *testing.T) {
	_, errs := checkSource(`
struct Box<T> {
    inner: T
}
typealias Many<T> List<T>
typealias Pairs<A, B> List<#(A, B)>
typealias Boxes<T> Many<Box<T>>
typealias Step<T> (T) -> T
typealias Boxed<T> Box<T>

fn firsts(ps: Pairs<Int, String>) -> Many<Int> {
    [1]
}
fn plain(xs: List<#(Int, String)>) -> List<Int> {
    firsts(xs)
}
fn wrap(n: Int) -> Boxes<Int> {
    [#Box{inner: n}]
}
fn twice<T>(f: Step<T>, x: T) -> T {
    f(f(x))
}
fn bump() -> Int {
    twice(fn n -> n + 1, 1)
}
fn open(b: Boxed<Int>) -> Int {
    #Boxed{inner} = b
    inner
}
fn make() -> Box<Int> {
    #Boxed{inner: 2}
}
`)
	expectNoErrors(t, errs)
}

func TestCheck_GenericTypeAliasArgumentsMustAgree(t *testing.T) {
	_, errs := checkSource(`
typealias Many<T> List<T>
fn f(xs: Many<Int>) -> List<String> {
    xs
}
`)
	expectError(t, errs, "expected List<String>, got List<Int>")
}

func TestCheck_GenericTypeAliasArity(t *testing.T) {
	_, errs := checkSource(`
typealias Many<T> List<T>
fn none(xs: Many) -> Int {
    0
}
fn two(xs: Many<Int, String>) -> Int {
    0
}
`)
	expectError(t, errs, "`Many` expects 1 type argument, got 0")
	expectError(t, errs, "`Many` expects 1 type argument, got 2")
}

func TestCheck_GenericTypeAliasUnusedParameter(t *testing.T) {
	_, errs := checkSource(`
typealias Count<T> Int
`)
	expectError(t, errs, "type parameter `T` is not used in the target of typealias `Count`, so every `Count<...>` would be the same type whatever `T` is")
}

func TestCheck_GenericTypeAliasCycles(t *testing.T) {
	_, errs := checkSource(`
typealias Nest<T> List<Nest<Int>>
typealias Ping<T> Pong<T>
typealias Pong<T> List<Ping<T>>
`)
	expectError(t, errs, "typealias 'Nest' refers to itself")
	expectError(t, errs, "typealias 'Ping' refers to itself (Ping → Pong → Ping)")
	expectError(t, errs, "typealias 'Pong' refers to itself (Pong → Ping → Pong)")
}

// A parameter named like a type is the parameter inside the target, so it
// is no cycle.
func TestCheck_GenericTypeAliasParameterShadowsAnAlias(t *testing.T) {
	_, errs := checkSource(`
typealias T<T> List<T>
fn f(xs: T<Int>) -> List<Int> {
    xs
}
`)
	expectNoErrors(t, errs)
}

// A struct literal's type name cannot write arguments, so an alias that is
// not its target's declaration with the parameters in order cannot name one.
func TestCheck_GenericTypeAliasLiteralNeedsItsArguments(t *testing.T) {
	_, errs := checkSource(`
struct Pair<A, B> {
    a: A
    b: B
}
typealias IntSecond<T> Pair<T, Int>
fn make() -> Pair<Int, Int> {
    #IntSecond{a: 1, b: 2}
}
`)
	expectError(t, errs, "`IntSecond` expects 1 type argument, got 0")
}

func TestCheck_GenericTypeAliasAcrossFiles(t *testing.T) {
	_, errs := checkSourceWithModules(t, `
import table
import table.{Rows, Tree}
typealias Nested<X> table.Rows<List<X>>
fn count(rows: Rows<Int>) -> List<#(String, Int)> {
    rows
}
fn lists(rows: Nested<Int>) -> List<#(String, List<Int>)> {
    rows
}
fn depth(t: table.Branch<Int>) -> Int {
    case t {
        table.Branch.Leaf -> 0
        table.Branch.Node(n) -> n
    }
}
fn leaf() -> Tree<Int> {
    table.Branch.Leaf
}
`, map[string]string{
		"table": `pub enum Tree<T> {
    Leaf
    Node(T)
}
pub typealias Rows<V> List<#(String, V)>
pub typealias Branch<T> Tree<T>
`,
	})
	expectNoErrors(t, errs)
}

// An impl through a typealias is its target's: the functions are the
// target's, under either name.
func TestCheck_ImplThroughTypeAlias(t *testing.T) {
	_, errs := checkSource(`
struct Pt {
    x: Int
}
struct Box<T> {
    inner: T
}
typealias P Pt
typealias Boxed<T> Box<T>
impl P {
    fn get(p: P) -> Int {
        p.x
    }
}
impl Boxed<T> {
    fn open(b: Boxed<T>) -> T {
        b.inner
    }
}
fn use_all() -> Int {
    Pt.get(#Pt{x: 1}) + P.get(#P{x: 2}) + Box.open(#Box{inner: 3}) + Boxed.open(#Boxed{inner: 4})
}
`)
	expectNoErrors(t, errs)
}

// The receiver an alias names is lowered to its target, with the arguments
// written in, at the receiver's position, so a target no impl may name gets
// the error writing it there gives (the orphan impl for `List<Int>`, which
// tests/10-generics-and-type-wrappers/typealias_impls_test.nomi checks).
func TestLowerDerives_ImplReceiverThroughTypeAlias(t *testing.T) {
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(`typealias Ints List<Int>
typealias Rows<V> Map<String, List<V>>
typealias Table Rows<Int>
impl Ints {
}
impl Display for Table {
}
`))
	lowered, errs := LowerDerives(nodes)
	if len(errs) > 0 {
		t.Fatalf("lowering errors: %v", errs)
	}
	var got []string
	for _, n := range lowered {
		if impl, ok := n.(*ast.ImplBlock); ok {
			got = append(got, impl.Receiver.TypeString())
			if line := impl.Receiver.LineNum(); line != impl.Line {
				t.Errorf("receiver %s placed on line %d, want the impl's line %d", impl.Receiver.TypeString(), line, impl.Line)
			}
		}
	}
	if want := []string{"List<Int>", "Map<String, List<Int>>"}; !slices.Equal(got, want) {
		t.Errorf("receivers %v, want %v", got, want)
	}
}

func TestCheck_ImplThroughAnImportedTypeAlias(t *testing.T) {
	_, errs := checkSourceWithModules(t, `
import shapes.{P, Pt}
impl Display for P {
    fn to_string(p: P) -> String {
        "p"
    }
}
`, map[string]string{
		"shapes": `pub struct Pt {
    x: Int
}
pub typealias P Pt
`,
	})
	expectError(t, errs, "`P` is a typealias another file declares; an impl through it is not supported, so name the type it stands for")
}

func TestCheck_TypeAlias(t *testing.T) {
	_, errs := checkSource(`
typealias Mapper (Int) -> Int
fn apply(f: Mapper, x: Int) -> Int { f(x) }
fn demo() -> Int { apply(fn n -> n + 1, 5) }
`)
	expectNoErrors(t, errs)
}
