package irbuild

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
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
    fn holds(b: self, x: T) -> Bool

    fn holds_both(b: self, x: T, y: T) -> Bool
        Holds.holds(b, x) and Holds.holds(b, y)
    end
end

struct Box2
    n: Int
    s: String
end

impl Holds<Int> for Box2
    fn holds(b: Box2, x: Int) -> Bool
        b.n == x
    end
end

impl Holds<String> for Box2
    fn holds(b: Box2, x: String) -> Bool
        b.s == x
    end
end

fn held_by<C, T>(c: C, x: T) -> Bool where C: Holds<T>
    C.holds(c, x)
end

fn main()
    b = Box2{n: 1, s: "a"}
    io.print(Box2.holds(b, 1))
    io.print(Holds.holds(b, "b"))
    io.print(held_by(b, "a"))
    io.print(Box2.holds_both(b, 1, 1))
    io.print(Holds.holds_both(b, "a", "b"))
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
    fn contains(b: Bag<T>, x: List<T>) -> Bool
        b.items == x
    end
end

struct Pairs<T>
    items: List<T>
end

impl Iter<List<T>> for Pairs<T>
    fn each_while(p: Pairs<T>, yield: (List<T>) -> Bool) -> Bool
        Iter.each_while(p.items, fn x -> yield([x, x]))
    end
end

fn main()
    b = Bag{items: [1, 2]}
    io.print(Contains.contains(b, [1, 2]))
    io.print(Bag.contains(b, [2]))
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

// A type that names itself at a strictly larger argument has endless
// instances. The builder builds them inside one another, and past
// typeInstCap refuses the next, so the program declines instead of the
// compiler running until it is killed. The front end accepts the program;
// the test fails if it starts rejecting it, and fails if the lowering
// starts retaining main, since nothing can lay `Nested<Int>` out.
func TestTypeInstCap_ATypeThatGrowsDeclines(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	defer lowersWithin(t, 5*time.Minute)()
	path := filepath.Join(t.TempDir(), "main.nomi")
	src := `import std::io

struct Nested<T>
    value: T
    inner: Option<Nested<List<T>>>
end

fn main()
    n = Nested{value: 1, inner: None}
    io.print(n.value)
end
`
	if err := os.WriteFile(path, []byte(src), 0600); err != nil {
		t.Fatal(err)
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatalf("the front end rejects the fixture, so nothing below is tested: %v", err)
	}
	declined := map[string]string{}
	p.Declines.Observed = func(fn, reason string) { declined[fn] = reason }
	res, _, err := GenerateIR(p)
	if err != nil {
		t.Fatal(err)
	}
	for _, m := range res.IR {
		for _, f := range m.Funcs() {
			if f.Name() == "main" {
				t.Fatalf("main was retained, but no instance of Nested can be laid out (declines: %v)", declined)
			}
		}
	}
	if reason := declined["main"]; !strings.Contains(reason, "Nested") {
		t.Fatalf("main declined with %q; want a reason naming Nested (declines: %v)", reason, declined)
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
