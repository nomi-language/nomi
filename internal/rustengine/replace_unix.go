//go:build unix

package rustengine

import (
	"fmt"
	"io"
	"os"
	"syscall"
)

// imageFile is a file that holds image, for the engine to read by its
// descriptor. It has no name any more, so nothing is left to remove however the
// program ends.
func imageFile(image []byte) (*os.File, error) {
	file, err := os.CreateTemp("", "nomi-engine-*")
	if err != nil {
		return nil, err
	}
	err = os.Remove(file.Name())
	if err == nil {
		_, err = file.Write(image)
	}
	if err == nil {
		_, err = file.Seek(0, io.SeekStart)
	}
	if err != nil {
		file.Close()
		return nil, err
	}
	return file, nil
}

// run has the engine take this process's place, so a signal that a terminal
// sends to every process of the command, or that anything sends to this one,
// reaches the program once. It returns only when the engine does not start.
func (e *Engine) run(image []byte, args []string) (int, error) {
	file, err := imageFile(image)
	if err != nil {
		return 0, err
	}
	defer file.Close()
	// Go's own descriptors are closed by an exec, and this one is not.
	fd, err := syscall.Dup(int(file.Fd()))
	if err != nil {
		return 0, err
	}
	defer syscall.Close(fd)
	argv := append([]string{e.bin, "run", fmt.Sprintf("/dev/fd/%d", fd)}, args...)
	return 0, &os.PathError{Op: "exec", Path: e.bin, Err: syscall.Exec(e.bin, argv, os.Environ())}
}
