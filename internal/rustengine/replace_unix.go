//go:build unix

package rustengine

import (
	"fmt"
	"io"
	"os"
	"syscall"
)

// run has the engine take this process's place, so a signal that a terminal
// sends to every process of the command, or that anything sends to this one,
// reaches the program once. It returns only when the engine does not start.
//
// The engine reads the image from a file that has no name any more, so nothing
// is left to remove however the program ends.
func (e *Engine) run(image []byte, args []string) (int, error) {
	file, err := os.CreateTemp("", "nomi-engine-*")
	if err != nil {
		return 0, err
	}
	defer file.Close()
	if err := os.Remove(file.Name()); err != nil {
		return 0, err
	}
	if _, err := file.Write(image); err != nil {
		return 0, err
	}
	if _, err := file.Seek(0, io.SeekStart); err != nil {
		return 0, err
	}
	// Go's own descriptors are closed by an exec, and this one is not.
	fd, err := syscall.Dup(int(file.Fd()))
	if err != nil {
		return 0, err
	}
	defer syscall.Close(fd)
	argv := append([]string{e.bin, "run", fmt.Sprintf("/dev/fd/%d", fd)}, args...)
	return 0, &os.PathError{Op: "exec", Path: e.bin, Err: syscall.Exec(e.bin, argv, os.Environ())}
}
