package vmhost

import (
	"os"
	"regexp"
	"strings"
	"testing"
)

// TestFinishedGameIsTheLastChaptersGame holds the book's last page, "The
// finished game", to the game its last chapter, "A different game each
// time", ends with: the page's one program is the last whole program of
// that chapter, file for file. A change to the game goes into both, or this
// fails and names the first file that differs.
func TestFinishedGameIsTheLastChaptersGame(t *testing.T) {
	const book = "../tour/src/content/docs/book/"
	fence := regexp.MustCompile("(?ms)^```nomi-(?:step|run)[^\n]*\n(.*?)^```$")
	programs := func(name string) []string {
		t.Helper()
		src, err := os.ReadFile(book + name)
		if err != nil {
			t.Fatal(err)
		}
		var whole []string
		for _, m := range fence.FindAllStringSubmatch(string(src), -1) {
			// A program of the whole game, not a fragment or a lesson.
			if strings.Count(m[1], "// FILE: ") > 5 {
				whole = append(whole, m[1])
			}
		}
		if len(whole) == 0 {
			t.Fatalf("%s holds no program of several files", name)
		}
		return whole
	}
	chapter := programs("a-different-game-each-time.md")
	page := programs("the-finished-game.md")
	if len(page) != 1 {
		t.Fatalf("the-finished-game.md holds %d programs, want 1", len(page))
	}
	want, got := chapter[len(chapter)-1], page[0]
	if want == got {
		return
	}
	files := func(program string) map[string]string {
		out := map[string]string{}
		parts := strings.Split(program, "// FILE: ")
		for _, p := range parts[1:] {
			name, body, _ := strings.Cut(p, "\n")
			out[name] = body
		}
		return out
	}
	w, g := files(want), files(got)
	for name, body := range w {
		if g[name] != body {
			t.Fatalf("the finished game's %s is not the last chapter's last program's", name)
		}
	}
	for name := range g {
		if _, ok := w[name]; !ok {
			t.Fatalf("the finished game has %s, which the last chapter's last program does not", name)
		}
	}
	t.Fatal("the finished game's files are the last chapter's in another order")
}
