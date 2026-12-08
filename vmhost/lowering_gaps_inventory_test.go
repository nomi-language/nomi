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
		fix:    "the builder: fromCall spells the converting `??`'s From call by the error type's owner name (kindOwnerName), which a List, Map or Unit error type lacks, and implWriting finds no impl for a List receiver (irScalarBuilder.fromCall | false | !isFn ¦¦ owner == \"\"); read the impl the checker recorded for the conversion instead of spelling it",
		reason: "a converting `??` whose `From` impl does not lower",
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
    n = count()??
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
}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, inventoryLoweringGaps...)
}
