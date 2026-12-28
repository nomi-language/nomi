package dap

// THE CONVERSATIONS, for an adapter that is to hold the same ones.
//
// When NOMI_EXPORT_DAP names a directory, each scripted session of this
// package's tests is written there as it ran, in a file named for its test
// and its place among the test's sessions. rust/nomi-dap/tests holds the Rust
// adapter to them:
//
//	NOMI_EXPORT_DAP=<an empty directory> go test ./internal/dap -run '^Test(Session|Travel|FunctionBreakpoints|StepInTargets|Locations)_' -count=1
//
// Each line is a step of the client's, as a JSON object with one of these:
//
//	request     a request, with its arguments and the response it had
//	wait        an event waited for, with all that came up to it (seen)
//	type        what was typed in the terminal, or null when that was closed
//	shows       a text waited for in the terminal
//	terminal    all that the terminal showed, once the program had ended

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"time"
)

const exportEnv = "NOMI_EXPORT_DAP"

// step adds a step to the session's export.
func (h *harness) step(step map[string]any) {
	if os.Getenv(exportEnv) == "" {
		return
	}
	line, err := json.Marshal(step)
	if err != nil {
		h.t.Fatal(err)
	}
	h.steps = append(append(h.steps, line...), '\n')
}

func (h *harness) export() {
	dir := os.Getenv(exportEnv)
	if dir == "" || h.t.Failed() {
		return
	}
	for n := 1; ; n++ {
		path := filepath.Join(dir, fmt.Sprintf("%s-%d.jsonl", h.t.Name(), n))
		file, err := os.OpenFile(path, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o644)
		if os.IsExist(err) {
			continue
		}
		if err != nil {
			h.t.Fatal(err)
		}
		if _, err := io.Copy(file, bytes.NewReader(h.steps)); err != nil {
			h.t.Error(err)
		}
		if err := file.Close(); err != nil {
			h.t.Error(err)
		}
		return
	}
}

// typing is what a test types in the terminal.
type typing struct {
	h *harness
	w *io.PipeWriter
}

func (t *typing) Write(p []byte) (int, error) {
	t.h.step(map[string]any{"type": string(p)})
	return t.w.Write(p)
}

func (t *typing) Close() error {
	t.h.step(map[string]any{"type": nil})
	return t.w.Close()
}

// showsInTerminal waits until the terminal shows text and the program has
// gone on to what it does next.
func (h *harness) showsInTerminal(text string) {
	h.t.Helper()
	h.step(map[string]any{"shows": text})
	deadline := time.Now().Add(10 * time.Second)
	for !strings.Contains(h.termOut.String(), text) && time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
	}
	// The read starts right after the prompt is printed.
	time.Sleep(300 * time.Millisecond)
}

// terminalEnds waits for the terminal's stub to end with the program, which
// it does once it has written everything.
func (h *harness) terminalEnds() {
	h.t.Helper()
	select {
	case <-h.termDone:
	case <-time.After(10 * time.Second):
		h.t.Fatal("the terminal stub did not end with the program")
	}
	h.step(map[string]any{"terminal": h.termOut.String()})
}
