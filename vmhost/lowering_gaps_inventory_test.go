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
		// irScalarBuilder.testImport/no: a block `import` of a std function
		// whose name the file declares too. The builder's name-keyed lookups
		// would answer the file's function, so it declines the block.
		name:   "gapBlockImportRebindsModuleFn",
		fix:    "builder",
		reason: "an `import` in a block that rebinds a name the module scope binds differently",
		src: `fn print(s: String) -> Int
    String.length(s)
end

test "block import"
    import std::io.print
    print("hi")
    assert True
end
`,
	},
}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, inventoryLoweringGaps...)
}
