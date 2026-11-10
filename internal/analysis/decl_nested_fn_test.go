package analysis

import "testing"

// A `fn` declared in an impl's function, in a parameter's default or in an
// interface's default gets its signature as one in a module-level
// function's body does, so its body and its call are checked and typed.
// Without the signature checkNestedFunc skipped the body, and expressions
// in it, and a call of it, had no type.
func TestDeclNestedFn_IsChecked(t *testing.T) {
	src := `fn far(k: Int, a: Int = {
    fn inner() -> Int {
        j = 1
        j + 1
    }
    inner()
}) -> Int {
    _ = k
    a
}

struct Mk {
    v: Int
}

impl Mk {
    pub fn make(_o: Mk) -> Int {
        fn inner() -> Int {
            j = 1
            j + 1
        }
        inner()
    }
}

interface Make {
    fn tag(x: self) -> Int

    fn make(_x: self) -> Int {
        fn inner() -> Int {
            j = 1
            j + 1
        }
        inner()
    }
}

impl Make for Mk {
    fn tag(m: Mk) -> Int {
        m.v
    }
}

fn run() -> Int {
    far(0) + Mk.make(Mk{v: 0}) + Make.make(Mk{v: 0})
}
`
	fa, nodes := checkNodes(t, src)
	for _, u := range UnresolvedExprs(fa, nodes) {
		t.Errorf("%d:%d: %s %s has %s", u.Line, u.Col, u.Node.NodeType(), u.Where, u.Missing)
	}
}

// The nested fn's body is checked, so an error in it is reported.
func TestDeclNestedFn_BodyErrorIsReported(t *testing.T) {
	for _, src := range []string{
		"struct Mk {\n    v: Int\n}\n\nimpl Mk {\n    pub fn make(_o: Mk) -> Int {\n        fn inner() -> Int {\n            \"nope\"\n        }\n        inner()\n    }\n}\n",
		"fn far(a: Int = {\n    fn inner() -> Int {\n        \"nope\"\n    }\n    inner()\n}) -> Int {\n    a\n}\n",
		"interface Make {\n    fn make(_x: self) -> Int {\n        fn inner() -> Int {\n            \"nope\"\n        }\n        inner()\n    }\n}\n",
	} {
		_, errs := checkSource(src)
		expectError(t, errs, "return type mismatch: expected Int, got String")
	}
}
