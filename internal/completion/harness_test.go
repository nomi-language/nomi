package completion

import (
	"crypto/sha256"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// cursorMark marks the cursor in a test's source, as the language
// server's completion tests mark it. It is not `|`, which Nomi uses for
// lambdas and pipes.
const cursorMark = "‸"

// splitMark takes the cursor mark out of src and answers its offset. When
// NOMI_LSP_QUESTIONS names a directory it writes src there too, after a line
// naming the test, for TestLSPExport (internal/lsp) to complete at the mark.
func splitMark(t *testing.T, src string) (content string, off int) {
	t.Helper()
	off = strings.Index(src, cursorMark)
	if off < 0 {
		t.Fatalf("source has no cursor mark %q:\n%s", cursorMark, src)
	}
	if dir := os.Getenv("NOMI_LSP_QUESTIONS"); dir != "" {
		test, _, _ := strings.Cut(t.Name(), "/")
		data := []byte(test + "\n" + src)
		if err := os.WriteFile(filepath.Join(dir, fmt.Sprintf("%x.marked", sha256.Sum256(data))), data, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return src[:off] + src[off+len(cursorMark):], off
}
