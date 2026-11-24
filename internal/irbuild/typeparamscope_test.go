package irbuild

import "testing"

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
