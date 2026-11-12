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
		// std's List.compare instantiated at a tuple holding a program's
		// struct reaches Comparable.compare on the tuple inside std, which
		// the instance does not lower ("stdlib instance
		// lists.List.compare<(Int, P)>: qualified call, Type.method:
		// Comparable.compare"), so a Range of such lists has no comparator.
		// `<` on such lists and Iter.sort over them decline in the
		// instance too. Site: rangeMake's "a range over an element with no
		// comparator".
		name:   "gapRangeOfListOfTupleWithProgramStruct",
		fix:    "builder",
		reason: "a range over an element with no comparator: List<(Int, P)>",
		src: `import std::io

struct P
    x: Int
end

derive Comparable for P

fn main()
    r = [(1, P{x: 1})]..[(2, P{x: 1})]
    io.inspect(Range.contains(r, [(1, P{x: 2})]))
end
`,
	},
}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, inventoryLoweringGaps...)
}
