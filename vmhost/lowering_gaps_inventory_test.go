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
		// A type named through a qualifier a block `import` rebinds (`import
		// std::xml as fmt` over the file's `import std::csv as fmt`). The
		// checker resolves `fmt.WriteOptions` in a struct literal or an
		// annotation through the file's binding (csv) and in an expression
		// such as a variant through the block's, so the builder declines
		// every type named through such a qualifier (blockRebindsQualifier).
		// A call or a value through it lowers.
		name:   "gapBlockAliasQualifiedType",
		fix:    "checker",
		reason: "a struct literal",
		noSkip: true,
		src: `import std::csv as fmt

test "block alias type"
    import std::xml as fmt

    o = fmt.WriteOptions{}
    assert o == o
end
`,
	},
}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, inventoryLoweringGaps...)
}
