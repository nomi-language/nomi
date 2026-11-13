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
		// A partial whose open slot has a computed default, after a slot it
		// leaves unmentioned whose default is computed too: the slot's
		// supplier evaluates the earlier default for the later one to read,
		// and the partial's call evaluates it again, so the builder
		// declines rather than run its effects twice. The fix evaluates
		// the earlier default once per call (or not at all in the supplier
		// when the later default does not read it). Site: partialCalleeDefault's
		// "after an unmentioned slot whose default is not either".
		name:   "gapPartialOpenSlotAfterUnmentionedComputedDefault",
		fix:    "builder",
		reason: "a partial's open slot whose default is not a literal, after an unmentioned slot whose default is not either",
		src: `import std::io

fn base() -> Int
    10
end

fn span(a: Int, b: Int = base() + 1, c: Int = base() * 2) -> Int
    a + b + c
end

fn main()
    g = &span(&1, c: &2)
    io.inspect(g(1, 5))
end
`,
	},
}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, inventoryLoweringGaps...)
}
