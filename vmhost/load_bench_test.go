package vmhost

import (
	"fmt"
	"os"
	"regexp"
	"strings"
	"testing"
	"time"
)

// BenchmarkLoadFinishedGame loads the beginners' book's finished game, the
// one build block of its last chapter (about 2,400 lines in 19 files), as
// the tour's page does: parsed, checked and lowered over a warm stdlib.
// Each iteration changes a comment, so no kept program answers it. It
// reports milliseconds per load.
func BenchmarkLoadFinishedGame(b *testing.B) {
	page, err := os.ReadFile("../tour/src/content/docs/book/the-finished-game.md")
	if err != nil {
		b.Fatal(err)
	}
	m := regexp.MustCompile("(?ms)^```nomi-run build\n(.*?)^```$").FindStringSubmatch(string(page))
	if m == nil {
		b.Fatal("the finished game's page has no build block")
	}
	src := m[1]
	Warm()
	b.ResetTimer()
	start := time.Now()
	for i := 0; i < b.N; i++ {
		s := strings.Replace(src, "fn main()", fmt.Sprintf("// %d %d\nfn main()", i, time.Now().UnixNano()), 1)
		if _, _, err := LoadMarked(s, "/tour"); err != nil {
			b.Fatal(err)
		}
	}
	b.ReportMetric(float64(time.Since(start).Milliseconds())/float64(b.N), "ms/load")
}
