package format

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

// unformattedAllowed lists the tracked .nomi files that stay as written
// because a test depends on the spelling `nomi fmt` would change. Each entry
// needs a reason; a file that is formatter-clean must not be listed.
var unformattedAllowed = map[string]string{
	"internal/irbuild/testdata/dbg_shapes.nomi":            "writes a wide list one element per line, which nomi fmt packs onto two, and TestDbg_MultiLineShapeIsExercised reads the line numbers its `dbg`s print",
	"internal/irbuild/testdata/normalize.nomi":             "spells composed and decomposed strings as `\\u{...}` escapes, which nomi fmt decodes into identical-looking text",
	"tree-sitter-nomi/test/highlight/predicate_names.nomi": "asserts the highlight of a `?` name in an import's member list with a `// ^` comment under the import; nomi fmt puts a blank line between the import and the comment, so the carets point at no code",
	"tree-sitter-nomi/test/highlight/bodies.nomi":          "asserts the highlight of `begin` in `x = begin` with a `// ^` comment in the block's body; nomi fmt moves the block under the binding, where no comment in the body can point at the keyword",
	"tree-sitter-nomi/test/highlight/question.nomi":        "assertions sit under a `then` stage that nomi fmt moves to a line of its own, with a blank line before the assertion comments",
}

// TestTrackedNomiFilesAreFormatted formats every tracked .nomi file and fails
// for each one whose formatted text differs from what is committed. A file a
// tool generated is held here too: generators write through
// `compiler.format`.
func TestTrackedNomiFilesAreFormatted(t *testing.T) {
	root, files := trackedNomiFiles(t)
	if len(files) < 100 {
		t.Fatalf("found %d tracked .nomi files under %s; the scan is not reading the repository", len(files), root)
	}
	tracked := map[string]bool{}
	for _, rel := range files {
		tracked[rel] = true
		src, err := os.ReadFile(filepath.Join(root, rel))
		if err != nil {
			if os.IsNotExist(err) {
				continue // deleted in the working tree, not yet committed
			}
			t.Fatal(err)
		}
		out, err := Format(string(src))
		_, allowed := unformattedAllowed[rel]
		switch {
		case err != nil && !allowed:
			t.Errorf("%s does not parse, so nomi fmt cannot format it: %v", rel, err)
		case err == nil && out != string(src) && !allowed:
			t.Errorf("%s is not formatted; from the repository root run `nomi fmt -w %s` "+
				"(or, if a test depends on its exact layout, add it to unformattedAllowed with the reason)", rel, rel)
		case err == nil && out == string(src) && allowed:
			t.Errorf("%s is formatter-clean; remove it from unformattedAllowed", rel)
		}
	}
	for rel := range unformattedAllowed {
		if !tracked[rel] {
			t.Errorf("unformattedAllowed lists %s, which is not a tracked .nomi file", rel)
		}
	}
}

// trackedNomiFiles answers the repository root and its tracked .nomi files,
// relative to it.
func trackedNomiFiles(t *testing.T) (string, []string) {
	t.Helper()
	top, err := exec.Command("git", "rev-parse", "--show-toplevel").Output()
	if err != nil {
		t.Fatalf("git rev-parse --show-toplevel: %v", err)
	}
	root := strings.TrimSpace(string(top))
	out, err := exec.Command("git", "-C", root, "ls-files", "-z", "--", "*.nomi").Output()
	if err != nil {
		t.Fatalf("git ls-files: %v", err)
	}
	var files []string
	for _, f := range strings.Split(string(out), "\x00") {
		if f != "" {
			files = append(files, f)
		}
	}
	return root, files
}
