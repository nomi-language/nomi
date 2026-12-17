package format

import "testing"

// A `concurrent` block that binds a name keeps the name on its opening
// line; the body's layout is a bare block's.
func TestFormat_ConcurrentBlockKeepsItsScopeName(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{
			"fn f() -> Int\n  concurrent   scope\n      1\n  end\nend\n",
			"fn f() -> Int\n    concurrent scope\n        1\n    end\nend\n",
		},
		{
			"fn f() -> Int\n    x =\n        concurrent outer\n            1\n        end\n    x\nend\n",
			"fn f() -> Int\n    x =\n        concurrent outer\n            1\n        end\n\n    x\nend\n",
		},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
		formatsTo(t, c.want, c.want)
	}
}
