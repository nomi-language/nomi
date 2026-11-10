package vmhost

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
		name: "a shared std module's bodies call its own functions short",
		fix: "builder: a body of a std module lowered once for the process (a function, a `once` initializer, a parameter default, " +
			"a generic instance) calls a function of the module only with every argument: one omitting a default, directly or " +
			"through a partial, declines, and so does a function of the module taking an Iter; its tests reach each of them fully",
		std: "hex", reason: "a direct callee that is also a stdlib sibling",
		alsoSkip: []string{"an ident bound nowhere this builder can see", "a named argument",
			"a direct callee outside this module's fn table"},
		src: "fn add3(a: Int, b: Int, c: Int = 100) -> Int {\n    a + b + c\n}\n\nfn make1() -> Int {\n    add3(1, 2)\n}\n\n" +
			"test \"matrix\" {\n    assert make1() == 103\n}\n",
	},
}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, matrixLoweringGaps...)
}
