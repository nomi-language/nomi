package vmhost

import "regexp"

// matrixLoweringGaps are the gaps the feature × context matrix found
// (feature_matrix_test.go): programs the front end accepts and the builder
// declines or panics on, each pinned by a minimal reproducer. They join
// knownLoweringGaps, so TestKnownLoweringGaps holds each reproducer to its
// decline. A gap whose reason the builder derives from the node alone
// (noSkip) excuses no matrix cell by that reason; mxKnown names the cells
// it fails by their shape. A gap with std set is one only that std
// module's own tests reach: its src is appended to the module.
var matrixLoweringGaps = []loweringGap{
	{
		name: "a shared std module's tests reach its own functions",
		fix:  "builder: a std module lowered once for the process names its own functions in its tests only qualified (`hex.encode`); a bare call, a function value, a named-argument call or a callback of one declines",
		std:  "hex", reason: "a direct callee that is also a stdlib sibling",
		alsoSkip: []string{"an ident bound nowhere this builder can see", "a named argument",
			"a direct callee outside this module's fn table",
			"an Iter.loop without a break, in a position that reads its value"},
		src: "test \"matrix\" {\n    assert encode(String.to_bytes(\"f\")) == \"66\"\n}\n",
	},
	{
		name:   "Vector and Set type arguments in a program-std module's tests",
		fix:    "builder: in std/presence's own tests a `subtests` row of type Vector<Int> or Set<Int>, or a bounded generic fn called at a Vector, has no kind",
		std:    "presence",
		reason: "a `subtests` row type outside the domain", alsoSkip: []string{"a direct callee that is not lowerable: has"},
		src: "test \"matrix\" {\n    subtests [#[1, 2]], got {\n        assert got == #[1, 2]\n    }\n}\n",
	},
	{
		name:   "Vector and Set type arguments in a shared std module's tests",
		fix:    "builder: in std/hex's own tests a `subtests` row of type Vector<Int> or Set<Int>, or a bounded generic fn called at a Vector, has no kind",
		std:    "hex",
		reason: "a `subtests` row type outside the domain", alsoSkip: []string{"a generic stdlib call whose type arguments are unsolved or outside the domain: hex.has"},
		src: "test \"matrix\" {\n    subtests [#[1, 2]], got {\n        assert got == #[1, 2]\n    }\n}\n",
	},
	{
		name:   "a derived Comparable's `<` in a program-std module",
		fix:    "builder: `<` over an enum std/presence declares and derives Comparable for declines in the module's tests",
		std:    "presence",
		reason: "the comparison operator `<`",
		src:    "enum Coin {\n    Penny\n    Dime\n}\n\nderive Equatable for Coin\nderive Comparable for Coin\n\ntest \"matrix\" {\n    assert Coin.Penny < Coin.Dime\n}\n",
	},
	{
		name:   "a derived FromJson in a program-std module",
		fix:    "builder: a struct std/presence declares and derives FromJson for reads its Maybe default as Maybe<Unit>",
		std:    "presence",
		reason: "json.Maybe.from_json<Unit>", alsoSkip: []string{"json.Maybe.to_json<Unit>"},
		src: "struct Jq {\n    a: Int\n}\n\nderive Equatable for Jq\nderive ToJson for Jq\nderive FromJson for Jq\n\n" +
			"test \"matrix\" {\n    assert FromJson.from_json<Jq>(ToJson.to_json(Jq{a: 2})) == Ok(Jq{a: 2})\n}\n",
	},
	{
		name: "derive Equatable over a function field in a std module",
		fix: "checker: in a std module the derive's field check admits a function field, which a program's file rejects " +
			"(no impl of `Equatable` for `(Int) -> Int`); the derived body then declines",
		std:    "presence",
		reason: "qualified call, Type.method: Equatable.equal", alsoSkip: []string{"qualified call, Type.method: Hashable.hash"},
		src: "struct Drv {\n    v: (Int) -> Int\n}\n\nderive Equatable for Drv\n\ntest \"matrix\" {\n    d = Drv{v: fn n: Int -> n + 1}\n    assert d == d\n}\n",
	},
	{
		name: "derive ToJson over a tuple field",
		fix: "checker: a tuple implements neither ToJson nor FromJson (spec §12 *Bounds and dispatch in generic code*), " +
			"and the derive's field check admits one",
		reason: "ToJson.to_json_field<(Int, String)>", noSkip: true,
		src: "import std::io\nimport std::json.{Json, ToJson}\n\nstruct Jsn {\n    v: (Int, String)\n}\n\n" +
			"derive ToJson for Jsn\n\nfn main() {\n    io.print(Json.encode(ToJson.to_json(Jsn{v: (1, \"a\")})))\n}\n",
	},
	{
		name: "derive ToJson over a Map with a non-String key",
		fix: "checker: std's ToJson and FromJson are for Map<String, V> alone, and the derive's field check admits a " +
			"Map<Int, Int> or Map<Show, Int>",
		reason: "ToJson.to_json_field<Map<Int, Int>>", noSkip: true,
		src: "import std::io\nimport std::json.{Json, ToJson}\n\nstruct Jsn {\n    v: Map<Int, Int>\n}\n\n" +
			"derive ToJson for Jsn\n\nfn main() {\n    io.print(Json.encode(ToJson.to_json(Jsn{v: %{1 => 2}})))\n}\n",
	},
	{
		name:   "a derived Equatable over a Range field",
		fix:    "builder: the derived equal compares a Range<Int> field through Equatable.equal, which declines",
		reason: "qualified call, Type.method: Equatable.equal", noSkip: true,
		src: "import std::io\n\nstruct Drv {\n    v: Range<Int>\n}\n\nderive Equatable for Drv\n\n" +
			"fn main() {\n    d = Drv{v: 1..4}\n    io.print(Debug.inspect(d == d))\n}\n",
	},
	{
		name:   "a derived Debug over an interface-valued field",
		fix:    "builder: the derived inspect of a field held as a program interface, here holding a List, declines",
		reason: "qualified call, Type.method: Debug.inspect", noSkip: true,
		src: "import std::io\n\ninterface Show {\n    fn show(value: self) -> String\n}\n\nimpl Show for List<T> {\n" +
			"    fn show(_xs: List<T>) -> String {\n        \"list\"\n    }\n}\n\nstruct Drv {\n    v: Show\n}\n\nderive Debug for Drv\n\n" +
			"fn main() {\n    d = Drv{v: [1, 2]}\n    io.print(Debug.inspect(d))\n}\n",
	},
	{
		name:   "Debug.inspect of an interface value holding a generic program type",
		fix:    "builder: Debug.inspect of a Labeled holding a Bx<Int> declines; the matrix reaches it through a derived Debug",
		reason: "qualified call, Type.method: Debug.inspect", noSkip: true,
		src: "import std::io\n\ninterface Labeled {\n    fn label(value: self) -> String\n}\n\nstruct Bx<T> {\n    v: T\n}\n\n" +
			"impl Labeled for Bx<T> {\n    fn label(_b: Bx<T>) -> String {\n        \"bx\"\n    }\n}\n\n" +
			"fn main() {\n    l: Labeled = Bx{v: 3}\n    io.print(Debug.inspect(l))\n}\n",
	},
	{
		name:   "an owner generic function's result widened into its enum",
		fix:    "builder: `Own.get(Own{v: Spot{n: 3}})` where a Shape is expected (Spot embedded in Shape) declines",
		reason: "qualified call, Type.method: Own.get", noSkip: true,
		src: "import std::io\n\nstruct Spot {\n    n: Int\n}\n\nenum Shape {\n    embeds Spot\n    Dot\n}\n\nstruct Own<A> {\n    v: A\n}\n\n" +
			"impl Own<A> {\n    pub fn get<A>(o: Own<A>) -> A {\n        o.v\n    }\n}\n\nfn take(a: Shape) -> Shape {\n    a\n}\n\n" +
			"fn main() {\n    io.print(Debug.inspect(take(Own.get(Own{v: Spot{n: 3}}))))\n}\n",
	},
}

// matrixCheckerGaps are the expressions the matrix found the checker
// leaving without a type. They join knownCheckerGaps.
var matrixCheckerGaps = []checkerGap{
	{
		name: "a fn nested in an impl function, a parameter default or another file's interface default",
		fix: "type the body and the call of a `fn` declared inside an impl block's function, a parameter's default " +
			"or an interface default inherited in another file, as one nested in a top-level fn is",
		match: regexp.MustCompile("`(j = 1|j \\+ 1|inner\\(\\))`"),
		src: "import std::io\n\nfn far(k: Int, a: Int = {\n    fn inner() -> Int {\n        j = 1\n        j + 1\n    }\n    inner()\n}) -> Int {\n    _ = k\n    a\n}\n\n" +
			"struct Mk {\n    v: Int\n}\n\nimpl Mk {\n    pub fn make(_o: Mk) -> Int {\n        fn inner() -> Int {\n            j = 1\n            j + 1\n        }\n        inner()\n    }\n}\n\n" +
			"fn main() {\n    io.print(Debug.inspect(far(0) + Mk.make(Mk{v: 0})))\n}\n",
	},
}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, matrixLoweringGaps...)
	knownCheckerGaps = append(knownCheckerGaps, matrixCheckerGaps...)
}
