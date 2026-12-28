package rustengine

import (
	"bytes"
	"encoding/json"
	"fmt"
	"math"
	"os"
	"path/filepath"
	"time"
)

// Image is what a manifest says of one image: what the engine needs to run it
// that it does not hold.
type Image struct {
	File string `json:"file"`
	// Failed says that File is no image. It is what a report says of a test
	// file that did not load, and stands where the file's tests would.
	Failed bool `json:"failed,omitempty"`
	// RunMain says to run main before the tests.
	RunMain bool `json:"run_main"`
	// Label is the path a report prints before each case's name, or "" for
	// the bare name.
	Label string `json:"label"`
	// Cwd is the directory a relative path of the program's file calls is
	// under, or "" for the working directory.
	Cwd string `json:"cwd,omitempty"`
}

// ImageFile is the name of a manifest's nth image, from 0.
func ImageFile(n int) string {
	if n == 0 {
		return "image.bin"
	}
	return fmt.Sprintf("image-%d.bin", n+1)
}

// WriteJSON writes v as the JSON file named file, a manifest among them.
func WriteJSON(file string, v any) error {
	var b bytes.Buffer
	enc := json.NewEncoder(&b)
	enc.SetEscapeHTML(false)
	enc.SetIndent("", "  ")
	if err := enc.Encode(v); err != nil {
		return err
	}
	return os.WriteFile(file, b.Bytes(), 0o644)
}

// Tests are the test files of one run, their images in a temporary directory.
type Tests struct {
	dir    string
	images []Image
}

// NewTests holds no test file yet. Close removes what it writes.
func NewTests() (*Tests, error) {
	dir, err := os.MkdirTemp("", "nomi-engine-*")
	return &Tests{dir: dir}, err
}

func (t *Tests) Close() { _ = os.RemoveAll(t.dir) }

// Empty reports whether no file has been added.
func (t *Tests) Empty() bool { return len(t.images) == 0 }

// Add adds a test file's image, whose cases a report names after label and
// whose relative paths are under cwd.
func (t *Tests) Add(image []byte, label, cwd string) error {
	return t.add(Image{File: ImageFile(len(t.images)), Label: label, Cwd: cwd}, image)
}

// AddFailed adds a test file that did not load, with what a report says of it.
func (t *Tests) AddFailed(report []byte) error {
	return t.add(Image{File: fmt.Sprintf("failed-%d.txt", len(t.images)+1), Failed: true}, report)
}

func (t *Tests) add(im Image, data []byte) error {
	t.images = append(t.images, im)
	return os.WriteFile(filepath.Join(t.dir, im.File), data, 0o600)
}

// Test runs every case of t, each for at most limit, or with no limit when it
// is zero, and answers the exit status: 0 when all passed, 1 when one failed or
// is blocked or a file did not load, and another when the engine broke down. The
// engine prints the report.
func (e *Engine) Test(t *Tests, limit time.Duration) (int, error) {
	manifest := struct {
		Images []Image `json:"images"`
		// CaseLimit is in milliseconds.
		CaseLimit int64 `json:"case_limit_ms,omitempty"`
	}{Images: t.images}
	if limit > 0 {
		manifest.CaseLimit = min(max(limit.Milliseconds(), 1), math.MaxInt32)
	}
	if err := WriteJSON(filepath.Join(t.dir, "manifest.json"), manifest); err != nil {
		return 0, err
	}
	return e.start("test", t.dir)
}
