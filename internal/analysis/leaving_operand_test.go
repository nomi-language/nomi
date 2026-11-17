package analysis_test

import "testing"

const leavingOperandDecls = `fn close(n: Int)
    _ = n
end

fn ident(n: Int) -> Int
    n
end

`

// A body's last statement that always evaluates an operand every path of
// which returns leaves in every path, so the body needs no result after
// it: a call's argument, a binding's value, a tuple's item, a `defer`
// call's argument, a branch whose block ends in one, and a callback whose
// last statement breaks in an operand.
func TestLeavingOperand_ABodyEndingInOneReturnsInEveryPath(t *testing.T) {
	for _, tc := range []struct{ name, fn string }{
		{"a call's argument", "fn f(c: Bool) -> Int\n    close(if c then return 1 else return 2)\nend\n"},
		{"a binding's value", "fn f(c: Bool) -> Int\n    _x = ident(if c then return 1 else return 2)\nend\n"},
		{"a tuple's item", "fn f(c: Bool) -> Int\n    _t = (ident(7), if c then return 1 else return 2)\nend\n"},
		{"a defer's argument", "fn f(c: Bool) -> Int\n    defer close(if c then return 1 else return 2)\nend\n"},
		{"a defer's argument, a case", "fn f(c: Bool) -> Int\n    defer close(case c\n        True -> return 1\n        False -> return 2\n    end)\nend\n"},
		{"an operand of an operand", "fn f(c: Bool) -> Int\n    defer close(ident(8) + if c then return 5 else return 6)\nend\n"},
		{"a branch ending in one", "fn f(c: Bool) -> Int\n    if c then\n        close(if c then return 3 else return 30)\n    else\n        return 4\n    end\nend\n"},
		{"a callback's break", "fn f(xs: List<Int>) -> Int\n    Iter.reduce(xs, 0, fn acc, x ->\n        close(if x > 2 then break acc else break acc + x)\n    end)\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(leavingOperandDecls + tc.fn)
			expectNoStdlibErrors(t, errs)
		})
	}
}

// An operand that leaves only in some paths, or one the statement does not
// always evaluate, leaves the body without a result.
func TestLeavingOperand_OneThatMayNotLeaveIsNoResult(t *testing.T) {
	for _, tc := range []struct{ name, fn, at string }{
		{"one arm goes on", "fn f(c: Bool) -> Int\n    defer close(if c then 1 else return 2)\nend\n",
			"defer close(if c then 1 else return 2)"},
		{"the right side of `and`", "fn f(c: Bool) -> Int\n    _b = c and (if c then return 1 else return 2)\nend\n",
			"_b = c and (if c then return 1 else return 2)"},
		{"a lambda's body", "fn f(c: Bool) -> Int\n    _g = fn -> if c then return 1 else return 2\nend\n",
			"_g = fn -> if c then return 1 else return 2"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := leavingOperandDecls + tc.fn
			_, errs := checkSourceWithStdlib(src)
			expectDiagAt(t, src, errs, "return type mismatch: expected Int, got Unit", tc.at)
		})
	}
}
