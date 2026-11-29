package lsp

import "testing"

// A std module's name answers with its path, the first paragraph
// of the module's `//#` comments (the paragraph its reference page opens
// with) and a link to that page.
func TestHover_StdModuleNameShowsItsDocs(t *testing.T) {
	runShapeHoverCases(t, "", []shapeHoverCase{
		{"an imported module's name", "import std::uuid\n\nfn main()\n  dbg ▮uuid.v4()\nend\n",
			[]string{"module `std::uuid`", "UUID", "More in the [reference](https://nomi-lang.org/reference/uuid/)"}, nil},
		{"the import line itself", "import std::▮uuid\n\nfn main()\n  dbg uuid.v4()\nend\n",
			[]string{"More in the [reference](https://nomi-lang.org/reference/uuid/)"}, nil},
		{"a module imported for testing", "import std::http::testing\n\nfn main()\n  dbg ▮testing.request(.Get, \"/\")\nend\n",
			[]string{"module `std::http::testing`", "Serves std::http's requests with a function instead of the network",
				"More in the [reference](https://nomi-lang.org/reference/http/testing/)"}, nil},
	})
}
