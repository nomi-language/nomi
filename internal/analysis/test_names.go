package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// DuplicateTestNameCode is the code of the error for a test whose full name
// an earlier test in the file already has. Args is that name.
const DuplicateTestNameCode = "duplicate-test-name"

// checkTestNames reports each test of the file whose full name, as `nomi
// test` prints and selects it, an earlier one already has. The name is the
// enclosing group's, then the test's own. A group with a `subtests` block
// names each row's tests with the row's label (ast.GroupRowLabels), so two
// groups of one name whose rows differ share no test name, and two rows
// with one label do.
//
// An attached `//!` test is not looked at: its name holds the lines it
// spans (frontend.AttachedTestName), which no other test starts on.
func (c *checker) checkTestNames(nodes []ast.Node) {
	first := map[string]int{}
	var walk func(nodes []ast.Node, prefix string)
	walk = func(nodes []ast.Node, prefix string) {
		for _, n := range nodes {
			t, ok := n.(*ast.TestDecl)
			if !ok || t.Body == nil {
				continue
			}
			switch {
			case t.Subtests != nil:
				for _, label := range ast.GroupRowLabels(t.Subtests) {
					walk(t.Body.Stmts, prefix+ast.GroupRowSegment(t.Name, label)+" / ")
				}
			case t.Group:
				walk(t.Body.Stmts, prefix+t.Name+" / ")
			default:
				name := prefix + t.Name
				line, dup := first[name]
				if !dup {
					first[name] = t.Line
					continue
				}
				c.report(TypeError{
					Line:    t.NameLine,
					Col:     t.NameCol,
					Message: fmt.Sprintf("duplicate test name %q; first declared at line %d", name, line),
					Code:    DuplicateTestNameCode,
					Args:    []string{name},
				})
			}
		}
	}
	walk(nodes, "")
}
