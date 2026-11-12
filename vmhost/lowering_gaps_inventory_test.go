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
		// irScalarBuilder.testImport/no: a block `import` that binds a module
		// alias the file's own imports bind to another module. A qualified
		// call resolves its qualifier by name, which would answer the file's
		// alias, so the builder declines the block.
		name:   "gapBlockImportRebindsModuleAlias",
		fix:    "builder",
		reason: "an `import` in a block that rebinds a name the module scope binds differently",
		src: `import std::strings as text

test "block alias"
    import std::io as text
    assert text.print("hi") == Unit
end
`,
	},
	{
		// irScalarBuilder.iterStage `chunks`: a chunk is a List of the
		// source's element, and an Iter element is in the value domain but
		// not in irRetainedListKind or irListTransportKind.
		name:   "gapChunksOfIters",
		fix:    "builder",
		reason: "qualified call, Type.method: Iter.chunks",
		noSkip: true,
		src: `test "chunks"
    seqs = [Iter.map([1, 2], fn n -> n), Iter.map([3], fn n -> n)]
    assert Iter.chunks(seqs, 1) |> Iter.count() == 2
end
`,
	},
	{
		// irScalarBuilder.iterStage `flatten` over a source of Lists: the
		// result is a List of the inner element, which an Iter element is
		// not in irRetainedListKind or irListTransportKind.
		name:   "gapFlattenListsOfIters",
		fix:    "builder",
		reason: "qualified call, Type.method: Iter.flatten",
		noSkip: true,
		src: `test "flatten"
    seqs = [Iter.map([1, 2], fn n -> n), Iter.map([3], fn n -> n)]
    assert Iter.flatten([seqs]) |> Iter.count() == 2
end
`,
	},
}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, inventoryLoweringGaps...)
}
