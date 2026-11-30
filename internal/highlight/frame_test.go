package highlight

import (
	"reflect"
	"testing"
)

// A file's frame is its imports' lines, main's header line and the line of
// the `end` that closes main, from the parsed file: an `end` of a block
// inside main is not main's, another function's lines are not the frame,
// and a file that does not parse answers nil, so the page keeps the frame
// it knew.
func TestFrameLines(t *testing.T) {
	cases := []struct {
		name  string
		src   string
		lines []int
		main  bool
	}{
		{"one import", "import play\n\nfn main()\n    play.circle(60) |> play.show()\nend\n", []int{1, 3, 5}, true},
		{"an import block", "import\n    std::io\n    std::text\nend\n\nfn main()\n    io.println(text.trim(\" a \"))\nend\n", []int{1, 2, 3, 4, 6, 8}, true},
		{"ends inside main", "fn main()\n    x = 3\n    if x > 2 then\n        dbg x\n    end\n    f = fn n: Int ->\n        n + 1\n    end\n    dbg f(x)\nend\n", []int{1, 10}, true},
		{"two functions", "import std::io\n\nfn twice(n: Int) -> Int\n    n * 2\nend\n\nfn main()\n    io.println(\"${twice(2)}\")\nend\n\nfn three() -> Int\n    3\nend\n", []int{1, 7, 9}, true},
		{"no main", "import std::io\n\npub fn hello()\n    io.println(\"hi\")\nend\n", []int{1}, false},
		{"nothing of a frame", "fn double(n: Int) -> Int\n    n * 2\nend\n", []int{}, false},
		{"does not parse", "import play\n\nfn main()\n    play.circle(60 |> play.show()\nend\n", nil, false},
	}
	for _, c := range cases {
		lines, main := FrameLines(c.src)
		if !reflect.DeepEqual(lines, c.lines) || main != c.main {
			t.Errorf("%s: FrameLines = %#v, %v; want %#v, %v\n%s", c.name, lines, main, c.lines, c.main, c.src)
		}
	}
}
