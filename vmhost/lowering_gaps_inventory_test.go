package vmhost

// inventoryLoweringGaps are the gaps the decline inventory found
// (testdata/lowering-declines.txt): decline sites no suite reached, each
// with a program the front end accepts and the builder declines at that
// site, and gaps found beside them while aiming programs at those sites.
// Each fix names the site keys its reproducer reaches, or the cause. They join
// knownLoweringGaps, so TestKnownLoweringGaps holds each reproducer to its
// decline. The program generator (lowering_gen_test.go) builds none of these
// shapes, so it needs no avoidance for them.
var inventoryLoweringGaps = []loweringGap{
	{
		name:   "gapOperatorInterfaceValue",
		fix:    "the builder: an operator interface held as a value (`n: BitwiseNot<V>`) applied by `~~~n` or `BitwiseNot.bitwise_not(n)` has a record no arm reads, so interfaceCall and bitwiseNot decline (irScalarBuilder.interfaceCall | false | unguarded, irScalarBuilder.bitwiseNot | false | unguarded); dispatch through the value's impl as a Display or Debug value does",
		reason: "a direct call's operand: f",
		noSkip: true,
		src: `import std::io

struct V
    x: Int
end

impl BitwiseNot<V> for V
    fn bitwise_not(value: V) -> V
        V{x: -value.x}
    end
end

fn f(n: BitwiseNot<V>) -> V
    ~~~n
end

fn g(n: BitwiseNot<V>) -> V
    BitwiseNot.bitwise_not(n)
end

fn main()
    io.print(f(V{x: 1}).x)
    io.print(g(V{x: 2}).x)
end
`,
	},
	{
		name:   "gapMutualLargerInstanceStruct",
		fix:    "the checker: two impl bodies that each build the other's larger instance (`Up.up(Wrap{w: b})` in Box's impl, `Up.up(Box{t: w})` in Wrap's) recurse polymorphically without bound, so instantiation stops at its depth and genericStructMake declines (irScalarBuilder.genericStructMake | false | !ok ¦¦ k.tag != tagNamed); decide whether to reject polymorphic recursion through impls or lower it without an instance per depth",
		reason: "a struct literal: Box",
		noSkip: true,
		src: `import std::io

pub interface Up
    fn up(value: self, n: Int) -> Int
end

pub struct Box<T>
    t: T
end

pub struct Wrap<T>
    w: T
end

impl Up for Box<T>
    fn up(b: Box<T>, n: Int) -> Int
        if n <= 0 then 0 else 1 + Up.up(Wrap{w: b}, n - 1)
    end
end

impl Up for Wrap<T>
    fn up(w: Wrap<T>, n: Int) -> Int
        if n <= 0 then 0 else 1 + Up.up(Box{t: w}, n - 1)
    end
end

fn main()
    io.print("${Up.up(Box{t: 1}, 3)}")
end
`,
	},
	{
		name:   "gapMutualLargerInstanceVariant",
		fix:    "the checker: as gapMutualLargerInstanceStruct, with enum variants built in each body, where variantStructLit declines (irScalarBuilder.variantStructLit | false | !ok ¦¦ k.tag != tagNamed ¦¦ k.def == nil)",
		reason: "a struct literal: Box.B",
		noSkip: true,
		src: `import std::io

pub interface Up
    fn up(value: self, n: Int) -> Int
end

pub enum Box<T>
    B {t: T}
end

pub enum Wrap<T>
    W {w: T}
end

impl Up for Box<T>
    fn up(b: Box<T>, n: Int) -> Int
        if n <= 0 then 0 else 1 + Up.up(Wrap.W{w: b}, n - 1)
    end
end

impl Up for Wrap<T>
    fn up(w: Wrap<T>, n: Int) -> Int
        if n <= 0 then 0 else 1 + Up.up(Box.B{t: w}, n - 1)
    end
end

fn main()
    io.print("${Up.up(Box.B{t: 1}, 3)}")
end
`,
	},
	{
		name:   "gapFromImplForListError",
		fix:    "the builder: fromCall spells the converting `try`'s From call by the error type's owner name (kindOwnerName), which a List, Map or Unit error type lacks, and implWriting finds no impl for a List receiver (irScalarBuilder.fromCall | false | !isFn ¦¦ owner == \"\"); read the impl the checker recorded for the conversion instead of spelling it",
		reason: "a converting `try` whose `From` impl does not lower",
		src: `import std::io

enum DbError
    Closed
end

impl From<DbError> for List<String>
    fn from(_e: DbError) -> List<String>
        ["db"]
    end
end

fn count() -> Result<Int, DbError>
    Err(.Closed)
end

fn handler() -> Result<Int, List<String>>
    n = try count()
    Ok(n)
end

fn main()
    io.inspect(handler())
end
`,
	},
	{
		name:   "gapPartialGenericInterfaceOpenDefault",
		fix:    "the builder: a partial over a generic interface's function that leaves a defaulted parameter open finds no impl item to fill it from, since reachedImplItem (irnamedarg.go) looks the interface up in g.ifaces, which holds no generic interface's instance",
		reason: "a lambda's final expression: capture parameter",
		noSkip: true,
		src: `import std::io

pub interface Grow<T>
    open fn grow(value: self, _by: T, n: Int = 1) -> List<self>
        if n > 0 then [value] else []
    end
end

pub struct Ring
    r: Int
end

impl Grow<Int> for Ring
    fn grow(g: Ring, _by: Int, n: Int = 2) -> List<Ring>
        [Ring{r: g.r + n}]
    end
end

fn main()
    ring = Ring{r: 2}
    h = &Grow.grow(&1, &2, &3)
    io.print("${List.length(h(ring, 5))}")
end
`,
	},
	{
		name:   "gapPartialGenericInterfaceFunctionOpenDefault",
		fix:    "the builder: a partial over an interface function with its own type parameters that leaves a defaulted parameter open finds no impl item to fill it from, since a generic impl function is withheld from the impl's items that reachedImplItem (irnamedarg.go) reads",
		reason: "a lambda's final expression: capture parameter",
		noSkip: true,
		src: `import std::io

pub interface Shift
    open fn shift<U>(value: self, _by: U, n: Int = 1) -> List<self>
        if n > 0 then [value] else []
    end
end

pub struct Ring
    r: Int
end

impl Shift for Ring
    fn shift<U>(g: Ring, _by: U, n: Int = 2) -> List<Ring>
        [Ring{r: g.r + n}]
    end
end

fn main()
    ring = Ring{r: 2}
    h = &Shift.shift(&1, &2, &3)
    io.print("${List.length(h(ring, "x"))}")
end
`,
	},
	{
		name: "gapDispatchedGenericInterfaceFunction",
		fix: "the builder, with a record from the checker: a call of an interface function with a type parameter of its own " +
			"on a value held as the interface (`Runner.within(runner, f)` with `runner: Runner`) has no dispatch, since " +
			"resolveIface marks the function `generic interface function` and erasedInterfacePlan refuses it " +
			"(irScalarBuilder.typeQualRoutes | false | plan == nil#1). A dispatch needs a symbol per type arguments and " +
			"each implementing block's function instantiated at them (methodInstance), and the impl function's type " +
			"parameters matched to the interface function's, which the checker's implSigMatcher decides and records nowhere",
		reason: "qualified call, Type.method: Runner.within",
		noSkip: true,
		src: `interface Runner
    fn within<T>(runner: self, body: (Runner) -> Result<T, String>) -> Result<T, String>
end

struct Plain
    name: String
end

impl Runner for Plain
    fn within<T>(runner: Plain, body: (Runner) -> Result<T, String>) -> Result<T, String>
        body(runner)
    end
end

fn use(runner: Runner) -> Result<Int, String>
    Runner.within(runner, fn _inner -> Ok(1))
end

fn main()
    dbg use(Plain{name: "a"})
end
`,
	},
	{
		name:   "gapDispatchedGenericInterfaceDefault",
		fix:    "as gapDispatchedGenericInterfaceFunction, for an `open fn` with a type parameter of its own that the implementing block inherits",
		reason: "qualified call, Type.method: Runner.within",
		noSkip: true,
		src: `interface Runner
    fn name(runner: self) -> String

    open fn within<T>(runner: self, body: (Runner) -> Result<T, String>) -> Result<T, String>
        body(runner)
    end
end

struct Plain
    name: String
end

impl Runner for Plain
    fn name(runner: Plain) -> String
        runner.name
    end
end

fn use(runner: Runner) -> Result<Int, String>
    Runner.within(runner, fn _inner -> Ok(1))
end

fn main()
    dbg use(Plain{name: "a"})
end
`,
	},
	{
		name:   "gapDispatchedGenericInterfaceFunctionThroughABound",
		fix:    "as gapDispatchedGenericInterfaceFunction, for `C.within(runner, f)` in a function bounded `where C: Runner` and called with a value held as Runner, so its instance dispatches",
		reason: "qualified call, Type.method: Runner.within",
		noSkip: true,
		src: `interface Runner
    fn within<T>(runner: self, body: (Runner) -> Result<T, String>) -> Result<T, String>
end

struct Plain
    name: String
end

impl Runner for Plain
    fn within<T>(runner: Plain, body: (Runner) -> Result<T, String>) -> Result<T, String>
        body(runner)
    end
end

fn use<C>(runner: C) -> Result<Int, String> where C: Runner
    C.within(runner, fn _inner -> Ok(1))
end

fn main()
    runner: Runner = Plain{name: "a"}
    dbg use(runner)
end
`,
	},
	{
		name: "gapBlockImportedInterfaceFunction",
		fix: "the builder: a bare call to an interface function a block imports (`import std::json.ToJson.to_json`, then " +
			"`to_json(4)`) has no route and declines (\"this call to `to_json`\") even where the module scope binds no " +
			"`to_json`; beside a local `fn to_json`, testImport declines the import first, since rebindsByRecord admits " +
			"no interface function until that route reads the callee the checker recorded " +
			"(irScalarBuilder.testImport/no | note | \"an `import` in a block that rebinds a name the module scope binds differently\"#1)",
		reason: "an `import` in a block that rebinds a name the module scope binds differently",
		src: `import std::io

fn to_json(n: Int) -> Int
    n + 1
end

fn encoded() -> String
    import std::json.Json
    import std::json.ToJson.to_json

    Json.encode(to_json(4))
end

fn main()
    io.print(encoded())
    io.print(to_json(1))
end
`,
	},
	{
		name: "gapEqualityAcrossInterfaceValues",
		fix: "the builder: compareOperands converts a concrete operand into the other's interface, but not one " +
			"interface value into another (`Equatable == (Equatable and Hashable)`) nor an operand inside an Option " +
			"or a tuple (`Some(e) == Some(1)`, `(e, 2) == (1, 2)` with `e: Equatable`); it should convert both " +
			"operands to the comparison type the checker recorded " +
			"(irScalarBuilder.compareOperands | false | !ok ¦¦ lk != rk#1)",
		reason: "the comparison operator `==`",
		noSkip: true,
		src: `import std::io

fn main()
    a: Equatable = 1
    b: Equatable and Hashable = 1
    io.inspect(a == b)
    e: Equatable = 1
    io.inspect(Some(e) == Some(1))
    io.inspect((e, 2) == (1, 2))
end
`,
	},
	{
		name: "gapDeferredUnitIterCall",
		fix: "the builder: `defer Iter.each(xs, fn x -> ...)` lowers to a call the IR does not mark deferrable " +
			"(an intrinsic iteration, not one call), so deferCall declines; it should defer a closure that makes the " +
			"call (irScalarBuilder.deferCall | note | \"a deferred call to a function that answers no value\"#1)",
		reason: "a deferred call to a function that answers no value",
		src: `import std::io

fn report(lines: List<String>)
    defer Iter.each(lines, fn line -> io.print(line))
    io.print("body")
end

fn main()
    report(["a", "b"])
end
`,
	},
	{
		name: "gapLeavingRegionInCaseGuard",
		fix: "the builder: an `if` whose every arm returns, inside a `case` guard, as the guard itself or as an " +
			"operand of the guard's call, has no route: the guard is lowered for its value, and inferredRegionValue and " +
			"typedRegionValue decline a region that leaves on every arm " +
			"(irScalarBuilder.inferredRegionValue | note | \"an `if` or `case` whose every arm leaves the body, used for its value\"#1, " +
			"irScalarBuilder.typedRegionValue | note | \"an `if` or `case` whose every arm leaves the body, used as an operand\"#1)",
		reason: "an `if` or `case` whose every arm leaves the body, used",
		src: `import std::io

fn yes?(b: Bool) -> Bool
    b
end

fn guard(n: Int, d: Bool) -> Int
    case n
        k when (if d then return 1 else return 2) -> k
        _ -> 0
    end
end

fn guarded(n: Int, d: Bool) -> Int
    case n
        k when yes?(if d then return 1 else return 2) -> k
        _ -> 0
    end
end

fn main()
    io.inspect(guard(1, True))
    io.inspect(guarded(1, False))
end
`,
	},
	{
		name: "gapNestedFnAttachedTest",
		fix: "a language decision: the checker accepts a `//!` attached test on a nested fn, which the spec describes " +
			"only for top-level functions, and the builder declines the nested fn; either the checker rejects the " +
			"attachment with a code, or nestedFunc lowers the fn and the test runs " +
			"(irScalarBuilder.nestedFunc/no | note | \"a nested fn: \" + why#1)",
		reason: "a nested fn: with decorators or attached tests",
		src: `import std::io

fn main()
    //! assert helper(1) == 2
    fn helper(n: Int) -> Int
        n + 1
    end

    io.inspect(helper(2))
end
`,
	},
	{
		name: "gapAssertedPipeBindingOutsideATestBody",
		fix: "the builder: a pipe binding a later assertion names bare records its `pipeline values:` stages only " +
			"in a test body's own statements (testBinding, testStagesRead over testAfter); bound in a function body " +
			"or in a block or arm nested in a test, irScalarBlock records the binding without them and assertDefinedAs " +
			"declines; the block's binding route should record the stages as testBinding does " +
			"(irScalarBuilder.assertDefinedAs | note | \"a defined-as block over a pipe binding\"#1)",
		reason: "a defined-as block over a pipe binding",
		src: `import
    std::assertions.AssertionFailure
    std::io
end

fn second() -> Result<Int, AssertionFailure>
    ys = [1, 2] |> Iter.map(&(&1 + 1)) |> Iter.to_list()
    assert [_, b] = ys
    Ok(b)
end

fn main()
    io.inspect(second())
end
`,
	},
	{
		name: "gapPipeStagesNotItsSpine",
		fix: "the builder: a pipe whose head holds another pipe (`Iter.map([1], fn x -> x |> inc()) |> ...`) has " +
			"stages pipeStagesRecordable does not take as its spine, so a `testing.check` over it, and a test's pipe " +
			"binding a later assertion names bare, decline instead of recording each prefix; the stage walk should " +
			"stop at the outer pipe's spine and treat a nested pipe as part of its head " +
			"(irScalarBuilder.testingCheck | note | \"a testing.check over a pipe whose stages are not its spine\"#1, " +
			"irScalarBuilder.testPipeStages | note | \"a defined-as block over a pipe whose stages are not its spine\"#1)",
		reason: "over a pipe whose stages are not its spine",
		src: `import
    std::io
    std::testing
end

fn inc(n: Int) -> Int
    n + 1
end

fn main()
    r = testing.check(Iter.map([1], fn x -> x |> inc()) |> Iter.to_list() |> List.first())
    io.inspect(r)
end

test "a pipe binding whose head holds a pipe in a lambda"
    ys = Iter.map([1], fn x -> x |> inc()) |> Iter.to_list()
    assert [y] = ys
    assert y == 2
end
`,
	},
}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, inventoryLoweringGaps...)
}
