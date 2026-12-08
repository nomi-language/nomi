package irbuild

import (
	"fmt"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A type parameter is its declaration, not its spelling. The builder enters a
// declaration while it lowers another one: a generic type's impl block is
// registered while the call that first names the instance is lowered, inside
// the caller's frame. A frame that opens a declaration hides the frames below
// it (substScope, visibleSubst), so a caller's parameter never answers for a
// callee's parameter of the same name. Before that, `fn make<S>` in `impl
// Box<M>`, reached from `fn mk<S>`, read mk's `S` as bound, was built as a
// plain member at mk's argument and declined its body's call to `id`; renaming
// mk's parameter made the same program run. Each program here spells the
// parameters of caller and callee alike. verifyLambdaProgram fails if the
// front end rejects one.
func TestTypeParamScope_SameSpellingAcrossDeclarations(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	cases := []struct{ name, src, want string }{
		{
			// The reported program: an impl function's own parameter, reached
			// from a generic caller whose parameter is spelled alike, whose
			// body calls another generic function.
			name: "ImplFnOwnParamAndCallerParam",
			src: `import std::io

struct Box<M>
    m: M
end

impl Box<M>
    fn make<S>(s: S, m: M) -> Box<M>
        _ = id(s)
        Box{m: id(m)}
    end
end

fn id<T>(t: T) -> T
    t
end

fn mk<S>(s: S) -> Box<Option<S>>
    Box.make(s, Some(s))
end

fn main()
    io.print(mk(1).m)
end
`,
			want: "Some(1)\n",
		},
		{
			// The same spelling at three depths: top, mid and the impl
			// function, with id spelled alike too.
			name: "ThreeDepths",
			src: `import std::io

struct Box<M>
    m: M
end

impl Box<M>
    fn make<S>(s: S, m: M) -> Box<M>
        _ = id(s)
        Box{m: id(m)}
    end
end

fn id<S>(s: S) -> S
    s
end

fn mid<S>(s: S) -> Box<Option<S>>
    Box.make(s, Some(id(s)))
end

fn top<S>(s: S) -> Box<Option<S>>
    mid(id(s))
end

fn main()
    io.print(top(1).m)
    io.print(top("a").m)
end
`,
			want: "Some(1)\nSome(a)\n",
		},
		{
			// The type's parameter and the impl function's own parameter
			// spelled as the caller's two, bound the other way round.
			name: "BlockAndOwnParamsSpelledAsTheCallers",
			src: `import std::io

struct Box<T>
    t: T
end

impl Box<T>
    fn pair<U>(b: Box<T>, u: U) -> (T, U)
        (id(b.t), id(u))
    end
end

fn id<T>(t: T) -> T
    t
end

fn go<T, U>(t: T, u: U) -> (U, T)
    Box.pair(Box{t: u}, t)
end

fn main()
    io.print(go(1, "x"))
end
`,
			want: "(x, 1)\n",
		},
		{
			// A std generic called from a user generic of the same spelling.
			// A std instance is built in its module's own gen, whose frames
			// are its own, so this held before; it stays held.
			name: "StdGenericFromUserGeneric",
			src: `import std::io

fn twice<T>(xs: List<T>) -> List<T>
    List.concat(xs, xs)
end

fn firsts<T>(xs: List<T>) -> Option<T>
    List.first(twice(xs))
end

fn main()
    io.print(firsts([1, 2]))
    io.print(firsts(["a"]))
end
`,
			want: "Some(1)\nSome(a)\n",
		},
		{
			// std::actors' Agent shape: a block whose functions name the
			// type's parameter, calling a function of another generic type's
			// block that declares a parameter of its own spelled alike.
			name: "AgentShape",
			src: `import std::io

struct Letter<M>
    message: M
end

struct Actor<M>
    letters: List<Letter<M>>
end

impl Actor<M>
    fn start<S>(state: S, handle: (S, M) -> S, message: M) -> (Actor<M>, S)
        (Actor{letters: [Letter{message:}]}, serve(state, handle, message))
    end
end

fn serve<S, M>(state: S, handle: (S, M) -> S, message: M) -> S
    handle(state, message)
end

struct Agent<S>
    actor: Actor<(S) -> S>
    state: S
end

impl Agent<S>
    fn start(state: S, change: (S) -> S) -> Agent<S>
        (actor, next) = Actor.start(state, apply, change)
        Agent{actor:, state: next}
    end
end

fn apply<S>(state: S, change: (S) -> S) -> S
    change(state)
end

fn main()
    io.print(Agent.start(1, fn n -> n + 1).state)
    io.print(Agent.start("a", fn s -> s + "b").state)
end
`,
			want: "2\nab\n",
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			verifyLambdaProgram(t, c.src, c.want)
		})
	}
}

// The generic interface an impl block implements binds its own parameters,
// which may share a spelling with the block's: `impl Holds<List<T>> for
// Box<T>` binds the block's `T` to Int and the interface's to List<Int>.
// The interface's frame is entered only around the code the block takes
// from the interface (enterIfaceCode), so the block's own functions resolve
// their `T` to the block's argument. Before that, the interface's frame lay
// over the block's, `get` was resolved at `Box<List<Int>>`, whose impls
// named `Box<List<List<Int>>>`, and `nomi check` never finished. An impl
// function's linkage name is its block's identity (implItemLink), so two
// blocks of one interface for one type stay two functions through objects.
// Each program runs under a deadline, so a regression fails and does not
// hang.
func TestTypeParamScope_InterfaceAndBlockSpelledAlike(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	cases := []struct{ name, src, want string }{
		{
			// The reported program.
			name: "ImplOfAnInterfaceAtTheBlocksParameterWrapped",
			src: `import std::io

interface Holds<T>
    fn get(value: self) -> T
end

struct Box<T>
    t: T
end

impl Holds<List<T>> for Box<T>
    fn get(b: Box<T>) -> List<T>
        [b.t]
    end
end

fn main()
    io.print(Holds.get(Box{t: 1}))
end
`,
			want: "[1]\n",
		},
		{
			// Two blocks of one generic interface for one type, each with
			// the interface's default inherited at its own arguments.
			name: "TwoImplsOfOneInterfaceForOneType",
			src: `import std::io

interface Holds<T>
    fn holds?(b: self, x: T) -> Bool

    fn holds_both?(b: self, x: T, y: T) -> Bool
        Holds.holds?(b, x) and Holds.holds?(b, y)
    end
end

struct Box2
    n: Int
    s: String
end

impl Holds<Int> for Box2
    fn holds?(b: Box2, x: Int) -> Bool
        b.n == x
    end
end

impl Holds<String> for Box2
    fn holds?(b: Box2, x: String) -> Bool
        b.s == x
    end
end

fn held_by?<C, T>(c: C, x: T) -> Bool where C: Holds<T>
    C.holds?(c, x)
end

fn main()
    b = Box2{n: 1, s: "a"}
    io.print(Box2.holds?(b, 1))
    io.print(Holds.holds?(b, "b"))
    io.print(held_by?(b, "a"))
    io.print(Box2.holds_both?(b, 1, 1))
    io.print(Holds.holds_both?(b, "a", "b"))
end
`,
			want: "True\nFalse\nTrue\nTrue\nFalse\n",
		},
		{
			// An interface default that names the interface's parameter,
			// inherited by a block whose own parameter is spelled alike and
			// bound to another type.
			name: "InheritedDefaultNamesTheInterfacesParameter",
			src: `import std::io

interface Holds<T>
    fn get(value: self) -> T

    fn twice(value: self) -> (T, T)
        (Holds.get(value), Holds.get(value))
    end
end

struct Box<T>
    t: T
end

impl Holds<List<T>> for Box<T>
    fn get(b: Box<T>) -> List<T>
        [b.t]
    end
end

fn main()
    io.print(Box.twice(Box{t: 1}))
    io.print(Holds.twice(Box{t: "a"}))
end
`,
			want: "([1], [1])\n([a], [a])\n",
		},
		{
			// A std interface with a parameter, implemented by a program's
			// generic type whose parameter is spelled alike.
			name: "StdInterfaceImplementedByAGenericTypeSpelledAlike",
			src: `import std::io

struct Bag<T>
    items: List<T>
end

impl Contains<List<T>> for Bag<T>
    fn contains?(b: Bag<T>, x: List<T>) -> Bool
        b.items == x
    end
end

struct Pairs<T>
    items: List<T>
end

impl Iter<List<T>> for Pairs<T>
    fn each_while?(p: Pairs<T>, yield: (List<T>) -> Bool) -> Bool
        Iter.each_while?(p.items, fn x -> yield([x, x]))
    end
end

fn main()
    b = Bag{items: [1, 2]}
    io.print(Contains.contains?(b, [1, 2]))
    io.print(Bag.contains?(b, [2]))
    io.print(Iter.to_list(Pairs{items: [1, 2]}))
end
`,
			want: "True\nFalse\n[[1, 1], [2, 2]]\n",
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			defer lowersWithin(t, 5*time.Minute)()
			verifyLambdaProgram(t, c.src, c.want)
			t.Run("linked through objects", func(t *testing.T) {
				defer LinkThroughObjects()()
				verifyLambdaProgram(t, c.src, c.want)
			})
		})
	}
}

// An instance built inside typeInstCap others is refused, with the reason
// that names the chain, and interned refused, so a later mention gets the
// same answer; one built inside fewer is laid out. A type whose parts hold
// itself at a larger argument is the checker's polymorphic-recursion
// error, so no checked program of that shape reaches the bound, and the
// bound is held here by setting the count where such a chain would have
// taken it.
func TestTypeInstCap_TheInstancePastTheBoundIsRefused(t *testing.T) {
	g := lowerableGen(t, "pub struct Box<T>\n  item: T\nend\n\nfn peek(b: Box<Int>) -> Int\n  b.item\nend\n")
	tpl := g.genericTemplates["Box"]
	if tpl == nil {
		t.Fatal("no `Box` template, so the bound has nothing to refuse")
	}
	instanceAt := func(arg kind) *typeDef {
		for _, d := range g.genericInstOrder {
			if d.genericOf == tpl && samePartsSlice(d.genericArgs, []kind{arg}) {
				return d
			}
		}
		return nil
	}
	g.genericInstNesting = typeInstCap
	if k, built := g.genericInstance(tpl, []kind{kindString}, nil); built || k != kindInvalid {
		t.Fatalf("Box<String> was built inside %d other instances, the bound", typeInstCap)
	}
	if d := instanceAt(kindString); d == nil || d.lowerable || d.why != "generic instantiation depth" ||
		!strings.Contains(d.whyDetail, "Box<String>") {
		t.Fatalf("the refused instance is not interned with the reason that names it: %+v", d)
	}
	if g.genericInstNesting != typeInstCap {
		t.Fatalf("the refusal left the count at %d, want %d", g.genericInstNesting, typeInstCap)
	}
	g.genericInstNesting = 0
	if _, built := g.genericInstance(tpl, []kind{kindString}, nil); built {
		t.Fatal("a later mention of the refused Box<String> was built")
	}
	g.genericInstNesting = typeInstCap - 1
	if _, built := g.genericInstance(tpl, []kind{kindFloat}, nil); !built {
		t.Fatalf("Box<Float> inside %d other instances, under the bound, was refused: %+v", typeInstCap-1, instanceAt(kindFloat))
	}
	if g.genericInstNesting != typeInstCap-1 {
		t.Fatalf("building Box<Float> left the count at %d, want %d", g.genericInstNesting, typeInstCap-1)
	}
}

// An instance whose arguments are made of more than typeInstSizeCap types is
// refused, with the reason that names the chain, however shallow it is
// built: here a `Box` of a `Box` and so on, each built from outside any
// other, so the depth stays 0 and only the size stops it. Impl bodies that
// each build a larger instance of the other's type and call its impl reach
// it this way, a step per body, which the checker does not see.
func TestTypeInstCap_AnInstanceOfTooManyTypesIsRefused(t *testing.T) {
	g := lowerableGen(t, "pub struct Box<T>\n  item: T\nend\n\nfn peek(b: Box<Int>) -> Int\n  b.item\nend\n")
	tpl := g.genericTemplates["Box"]
	if tpl == nil {
		t.Fatal("no `Box` template, so the bound has nothing to refuse")
	}
	k := kindInt
	for i := 0; ; i++ {
		next, built := g.genericInstance(tpl, []kind{k}, nil)
		if !built {
			if i != typeInstSizeCap {
				t.Fatalf("refused at %d types, want past %d", i+1, typeInstSizeCap)
			}
			break
		}
		if i > typeInstSizeCap {
			t.Fatalf("built a Box of %d types, past the bound of %d", i+1, typeInstSizeCap)
		}
		k = next
	}
	d := g.genericInstOrder[len(g.genericInstOrder)-1]
	if d.lowerable || d.why != "generic instantiation depth" || !strings.Contains(d.whyDetail, "the chain does not terminate") {
		t.Fatalf("the refused instance is not interned with the reason that names it: %+v", d)
	}
}

// Two generic types whose impl blocks each name a larger instance of the
// other (`fn wrap(b: Box<T>) -> Wrap<Box<T>>` in `impl Box<T>`, `fn box(w:
// Wrap<T>) -> Box<Wrap<T>>` in `impl Wrap<T>`) would build a chain when an
// instance's blocks are registered, each block's signature naming the next
// instance. Each such function is withheld from its block
// (expansiveImplItem) and built only when a call names it, so the instance
// builds at once. The checker accepts each shape here: a chain that grows
// by one type at each step, one that doubles through a tuple, and one that
// doubles through types of two parameters. Each is built within a budget of
// genericInstance calls that panics past it, with no instance refused and
// none built but the one asked for and what its fields name.
func TestTypeInstCap_BlocksThatNameEachOthersLargerInstanceBuildInFewSteps(t *testing.T) {
	cases := []struct {
		name, src, tpl string
		args           []analysis.Type
	}{
		{
			name: "GrowsByOne",
			src: `struct Box<T>
    t: T
end

struct Wrap<T>
    w: T
end

impl Box<T>
    fn wrap(b: Box<T>) -> Wrap<Box<T>>
        Wrap{w: b}
    end
end

impl Wrap<T>
    fn box(w: Wrap<T>) -> Box<Wrap<T>>
        Box{t: w}
    end
end
`,
			tpl:  "Box",
			args: []analysis.Type{analysis.TypeInt},
		},
		{
			name: "DoublesThroughATuple",
			src: `struct Box<T>
    t: T
end

struct Wrap<T>
    w: T
end

impl Box<T>
    fn wrap(b: Box<T>) -> Wrap<(T, T)>
        Wrap{w: (b.t, b.t)}
    end
end

impl Wrap<T>
    fn box(w: Wrap<T>) -> Box<(T, T)>
        Box{t: (w.w, w.w)}
    end
end
`,
			tpl:  "Box",
			args: []analysis.Type{analysis.TypeInt},
		},
		{
			name: "DoublesThroughTwoParameters",
			src: `struct P<A, B>
    a: A
    b: B
end

struct Q<A, B>
    a: A
    b: B
end

impl P<A, B>
    fn q(p: P<A, B>) -> Q<P<A, B>, P<A, B>>
        Q{a: p, b: p}
    end
end

impl Q<A, B>
    fn p(q: Q<A, B>) -> P<Q<A, B>, Q<A, B>>
        P{a: q, b: q}
    end
end
`,
			tpl:  "P",
			args: []analysis.Type{analysis.TypeInt, analysis.TypeInt},
		},
	}
	const budget = 4000
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			g := lowerableGen(t, c.src)
			tpl := g.genericTemplates[c.tpl]
			if tpl == nil {
				t.Fatalf("no `%s` template, so nothing is instantiated", c.tpl)
			}
			args := make([]kind, len(c.args))
			for i := range args {
				args[i] = kindInt
			}
			defer lowersWithin(t, time.Minute)()
			g.genericInstCalls, g.genericInstBudget = 0, budget
			if _, built := g.genericInstance(tpl, args, c.args); !built {
				t.Fatalf("%s<Int> was refused; its blocks' functions that name a larger instance are not withheld", c.tpl)
			}
			for _, d := range g.genericInstOrder {
				if !d.lowerable {
					t.Fatalf("%s<%s> was refused (%s: %s)", d.nomi, kindsNomi(d.genericArgs), d.why, d.whyDetail)
				}
			}
			if n := len(g.genericInstOrder); n > 1 {
				t.Fatalf("built %d instances for %s<Int>, whose fields name no other", n, c.tpl)
			}
			t.Logf("%d instances, %d genericInstance calls", len(g.genericInstOrder), g.genericInstCalls)
		})
	}
}

// lowersWithin panics, failing the test binary with a message, when the
// test it is deferred in runs past d: a lowering that loops ends the run
// instead of holding it. It returns the stop.
func lowersWithin(t *testing.T, d time.Duration) func() {
	name := t.Name()
	timer := time.AfterFunc(d, func() {
		panic(fmt.Sprintf("%s did not finish in %s: the lowering does not terminate", name, d))
	})
	return func() { timer.Stop() }
}

// TestEverySubstEntryHasANameAndAScope fails for an entry the census cannot
// name or whose frame does not say whether it opens a declaration.
func TestEverySubstEntryHasANameAndAScope(t *testing.T) {
	for e := substEntry(0); e < substEntries; e++ {
		info := substEntryInfo[e]
		if info.name == "" {
			t.Errorf("substitution entry %d has no census name", e)
		}
		if info.scope == substScopeUnset {
			t.Errorf("substitution entry %q does not say whether its frame opens a declaration (substScope)", info.name)
		}
	}
}
