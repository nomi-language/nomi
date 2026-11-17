package vmhost

// inventoryLoweringGaps are the gaps the decline inventory found
// (testdata/lowering-declines.txt): decline sites no suite reached, each
// with a program the front end accepts and the builder declines at that
// site. Each fix names the site keys its reproducer reaches. They join
// knownLoweringGaps, so TestKnownLoweringGaps holds each reproducer to its
// decline. The program generator (lowering_gen_test.go) builds none of these
// shapes, so it needs no avoidance for them.
var inventoryLoweringGaps = []loweringGap{
	{
		name: "gapStructUpdateSpreadPatch",
		fix: "the builder: structUpdateCall takes a bare patch literal and declines one with a spread " +
			"(irScalarBuilder.structUpdateCall | false | lit.TypeName != nil ¦¦ lit.Spread != nil#1), which the checker types as a patch",
		reason: "qualified call, Type.method: Struct.update",
		noSkip: true,
		src: `import std::io

struct Point
    x: Int
    y: Int
end

fn main()
    p = Point{x: 1, y: 2}
    q = Struct.update(p, {..p, x: 3})
    io.print(q.x)
end
`,
	},
	{
		name: "gapStructUpdateNamedPatch",
		fix: "the builder, or the checker if a whole struct is no patch: structUpdateCall declines a patch literal that names its type " +
			"(irScalarBuilder.structUpdateCall | false | lit.TypeName != nil ¦¦ lit.Spread != nil#1)",
		reason: "qualified call, Type.method: Struct.update",
		noSkip: true,
		src: `import std::io

struct Point
    x: Int
    y: Int
end

fn main()
    p = Point{x: 1, y: 2}
    q = Struct.update(p, Point{x: 3, y: 9})
    io.print(q.y)
end
`,
	},
	{
		name: "gapBareVariantWithBraces",
		fix: "the checker, which rejects a field on a bare variant and admits the empty braces, or the builder: variantStructLitOf builds only a struct-shaped variant " +
			"(irScalarBuilder.variantStructLitOf | false | v == nil ¦¦ !irStructShapedVariant(v)#1)",
		reason: "a struct literal: Shape.Dot",
		noSkip: true,
		src: `import std::io

enum Shape
    Circle {radius: Int}
    Dot
end

derive Debug for Shape

fn main()
    b = Shape.Dot{}
    io.inspect(b)
end
`,
	},
	{
		name: "gapRecursiveNestedFnNamedArgs",
		fix: "the builder: a nested fn's call to itself is an indirect call whose callee carries no parameter names, so a named argument does not place " +
			"(irScalarBuilder.indirectCall | false | !planned#1)",
		reason: "a named argument",
		noSkip: true,
		src: `import std::io

fn main()
    fn fact(n: Int, acc: Int = 1) -> Int
        if n <= 1 then acc else fact(acc: acc * n, n: n - 1)
    end
    io.print(fact(n: 5))
end
`,
	},
	{
		name: "gapRangeUserInterfaceCall",
		fix: "the builder: `Range.method` goes to rangeCall, which lowers only the functions std declares on a Range " +
			"(irScalarBuilder.rangeCall | false | unguarded#1); a program's own interface implemented for a Range is called through the interface",
		reason: "qualified call, Type.method: Range.describe",
		noSkip: true,
		src: `import std::io

interface Describe
    fn describe(value: self) -> String
end

impl Describe for Range<Int>
    fn describe(r: Range<Int>) -> String
        "range from ${Range.start(r)}"
    end
end

fn main()
    io.print(Range.describe(1..3))
end
`,
	},
	{
		name: "gapPartialOverFunctionValue",
		fix: "the builder: a partial application over a local bound to a named function finds no parameter declarations for it " +
			"(irScalarBuilder.partialCallee | false | plan == nil ¦¦ plan.source == nil ¦¦ len(plan.names) != len(plan.source.Params)#1)",
		reason: "a partial application over a callee whose parameters the builder cannot see",
		src: `import std::io

fn sub(a: Int, b: Int = 1) -> Int
    a - b
end

fn main()
    g = sub
    q = &g(&1, 3)
    io.print(q(9))
end
`,
	},
	{
		name: "gapPartialOverRecursiveNestedFn",
		fix: "the builder: a partial application over a nested fn, inside that fn's own body, finds no parameter declarations for it " +
			"(irScalarBuilder.partialCallee | false | plan == nil ¦¦ plan.source == nil ¦¦ len(plan.names) != len(plan.source.Params)#1)",
		reason: "a partial application over a callee whose parameters the builder cannot see",
		src: `import std::io

fn main()
    fn walk(n: Int, acc: Int = 0) -> Int
        step = &walk(acc: &1, n: n - 1)
        if n <= 0 then acc else step(acc + n)
    end
    io.print(walk(3))
end
`,
	},
}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, inventoryLoweringGaps...)
}
