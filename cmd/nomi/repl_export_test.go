package main

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// TestReplExport writes what the REPL says for each script of
// rust/nomi-cli/tests/cases/repl.txt to the empty directory
// NOMI_REPL_EXPORT names, an absolute path, for the Rust command's REPL to say
// the same (rust/nomi-cli/tests/repl/main.rs). Without the variable it is
// skipped.
//
// A script starts with a line `== repl <its name>`, and is the lines after
// `source` that start with a `|`. The n-th is run with a piped input, in a
// directory of its own that holds notes/a.txt, and its transcript is the file
// n.txt. Each line of a transcript has `1 ` before it when it went to standard
// output and `2 ` when it went to standard error, in the order they were
// written, and a text without its last line break ends in `\`.
func TestReplExport(t *testing.T) {
	out := os.Getenv("NOMI_REPL_EXPORT")
	if out == "" {
		t.Skip("writes the REPL's transcripts for the Rust command; set NOMI_REPL_EXPORT to an empty directory")
	}
	text, err := os.ReadFile(filepath.Join(repoRoot(t), "rust", "nomi-cli", "tests", "cases", "repl.txt"))
	if err != nil {
		t.Fatal(err)
	}
	scripts := strings.Split("\n"+string(text), "\n== repl ")[1:]
	if len(scripts) < 100 {
		t.Fatalf("repl.txt holds %d scripts, and has at least 100", len(scripts))
	}
	for i, script := range scripts {
		_, body, _ := strings.Cut(script, "\nsource\n|")
		body, _, _ = strings.Cut(body, "\nsays\n")
		lines := strings.ReplaceAll(body, "\n|", "\n")
		dir := t.TempDir()
		mustWrite(t, filepath.Join(dir, "notes", "a.txt"), "alpha\n")
		t.Chdir(dir)
		var said transcript
		replScript(strings.NewReader(lines), said.to("1"), said.to("2"))
		if err := os.WriteFile(filepath.Join(out, fmt.Sprint(i, ".txt")), []byte(said.String()), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	t.Logf("%d transcripts", len(scripts))
}

// transcript is what was written to two streams, in the order of the writes.
type transcript struct {
	streams, texts []string
}

type transcriptStream struct {
	of   *transcript
	name string
}

func (t *transcript) to(name string) transcriptStream { return transcriptStream{t, name} }

func (s transcriptStream) Write(p []byte) (int, error) {
	t := s.of
	if n := len(t.streams); n == 0 || t.streams[n-1] != s.name {
		t.streams = append(t.streams, s.name)
		t.texts = append(t.texts, "")
	}
	t.texts[len(t.texts)-1] += string(p)
	return len(p), nil
}

func (t *transcript) String() string {
	var b strings.Builder
	for i, text := range t.texts {
		whole := strings.HasSuffix(text, "\n")
		for line := range strings.SplitSeq(strings.TrimSuffix(text, "\n"), "\n") {
			fmt.Fprintf(&b, "%s %s\n", t.streams[i], line)
		}
		if !whole {
			b.WriteString("\\\n")
		}
	}
	return b.String()
}
