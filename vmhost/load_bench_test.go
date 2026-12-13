package vmhost

import (
	"fmt"
	"os"
	"regexp"
	"strings"
	"testing"
	"time"
)

// finishedGame is the beginners' book's finished game, the one build block
// of its last chapter (about 2,400 lines in 19 files).
func finishedGame(b *testing.B) string {
	page, err := os.ReadFile("../tour/src/content/docs/book/the-finished-game.md")
	if err != nil {
		b.Fatal(err)
	}
	m := regexp.MustCompile("(?ms)^```nomi-run build\n(.*?)^```$").FindStringSubmatch(string(page))
	if m == nil {
		b.Fatal("the finished game's page has no build block")
	}
	return m[1]
}

// benchmarkFinishedGame loads the finished game as the tour's page does,
// parsed, checked and lowered over a warm stdlib, and then calls then with
// the program. Each iteration changes a comment, so no kept program
// answers it. It reports milliseconds per iteration.
func benchmarkFinishedGame(b *testing.B, then func(*Program) error) {
	src := finishedGame(b)
	Warm()
	b.ResetTimer()
	start := time.Now()
	for i := 0; i < b.N; i++ {
		s := strings.Replace(src, "fn main()", fmt.Sprintf("// %d %d\nfn main()", i, time.Now().UnixNano()), 1)
		p, _, err := LoadMarked(s, "/tour")
		if err == nil {
			err = then(p)
		}
		if err != nil {
			b.Fatal(err)
		}
	}
	b.ReportMetric(float64(time.Since(start).Milliseconds())/float64(b.N), "ms/load")
}

// BenchmarkLoadFinishedGame loads the finished game and every one of its
// test files, as a run that ends and runs its tests does.
func BenchmarkLoadFinishedGame(b *testing.B) {
	benchmarkFinishedGame(b, (*Program).LoadTests)
}

// BenchmarkStartFinishedGame loads the finished game and builds the image
// a picture's Play starts (RunImage), with its test files left for the
// run's end, as the page's nomiBuildPicture does.
func BenchmarkStartFinishedGame(b *testing.B) {
	benchmarkFinishedGame(b, func(p *Program) error {
		_, _, err := p.RunImage()
		return err
	})
}
