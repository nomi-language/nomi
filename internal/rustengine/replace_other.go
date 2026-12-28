//go:build !unix

package rustengine

import (
	"os"
	"path/filepath"
)

// run runs the engine as a child process, where no process can take another's
// place.
func (e *Engine) run(image []byte, args []string) (int, error) {
	dir, err := os.MkdirTemp("", "nomi-engine-*")
	if err != nil {
		return 0, err
	}
	defer os.RemoveAll(dir)
	file := filepath.Join(dir, "image.bin")
	if err := os.WriteFile(file, image, 0o600); err != nil {
		return 0, err
	}
	return e.start(append([]string{"run", file}, args...)...)
}
