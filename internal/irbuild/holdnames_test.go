package irbuild

// holdNamesForTest files p's linkage names for the rest of the test
// binary's life, as GenerateIR holds them while it lowers (holdDeclKeys).
// A test that builds a gen by hand calls it first: a key that names one of
// the program's declarations is spelled by its linkage path, and
// writeDeclKey panics for a declaration no lowering holds.
func holdNamesForTest(p *Program) {
	holdDeclKeys(programLinkNames(p))
}
