package lsp

import (
	"strings"
	"testing"
)

func TestCompletion_KeywordsByPosition(t *testing.T) {
	top := complete(t, "‸\n")
	labelsInclude(t, top, "fn", "struct", "enum", "impl", "import", "group", "pub")
	labelsExclude(t, top, "return", "defer", "if")

	stmt := complete(t, "fn f(n: Int) -> Int\n  total = n * 2\n  ‸\nend\n")
	labelsInclude(t, stmt, "return", "defer", "with", "assert", "if", "case", "n", "total")
	labelsExclude(t, stmt, "struct", "impl", "group")

	operand := complete(t, "fn f(n: Int) -> Int\n  total = ‸\nend\n")
	labelsInclude(t, operand, "if", "case", "n")
	labelsExclude(t, operand, "return", "defer", "struct")
}

func TestCompletion_TypePositionOffersTypes(t *testing.T) {
	src := "struct Point\n  x: Int\nend\n\nfn helper() -> Int\n  1\nend\n\nfn f(p: ‸) end\n"
	items := complete(t, src)
	labelsInclude(t, items, "Int", "String", "Point", "Option", "List")
	labelsExclude(t, items, "helper", "if", "Some")
}

func TestCompletion_NothingInStringsCommentsAndNewNames(t *testing.T) {
	for _, src := range []string{
		"fn f()\n  x = \"pre‸\"\n  x\nend\n",
		"fn f()\n  // pre‸\nend\n",
		"fn f(na‸: Int) {}\n",
	} {
		if items := complete(t, src); len(items) != 0 {
			t.Errorf("%q: completion offers %v, want nothing", src, itemLabels(items))
		}
	}
}

func TestCompletion_TestGroupLinesNotYetWritten(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{"empty group", "group \"g\"\n  ‸\nend\n", "clock,boot,setup,test"},
		{"after boot", "group \"g\"\n  boot server.boot(s)\n  ‸\nend\n", "clock,setup,test"},
		{"after a test", "group \"g\"\n  test \"t\"\n    assert true\n  end\n  ‸\nend\n", "clock,boot,setup,test"},
		{"setup below the cursor", "group \"g\"\n  ‸\n  setup\n    1\n  end\nend\n", "clock,boot,test"},
	}
	for _, c := range cases {
		items := complete(t, c.src)
		if got := strings.Join(itemLabels(items), ","); got != c.want {
			t.Errorf("%s: group lines = %s, want %s", c.name, got, c.want)
		}
	}
}

func TestCompletion_PatternPositionOffersVariants(t *testing.T) {
	items := complete(t, "fn f(m: Option<Int>) -> Int\n  case m\n    So‸\n  end\nend\n")
	labelsInclude(t, items, "Some")
	labelsExclude(t, items, "f", "if")
}

func TestCompletion_PredicateNamePrefix(t *testing.T) {
	src := "fn is_empty(s: String) -> Bool\n  s == \"\"\nend\n\nfn f()\n  is_empty‸\nend\n"
	labelsInclude(t, complete(t, src), "is_empty")
}
