//go:build unix

package rustengine

import (
	"os"
	"os/exec"
)

// Debug starts the engine on the program of image, or on its tests, which runs
// once it is asked to.
func (e *Engine) Debug(image []byte, args []string) (*Debugging, error) {
	file, err := imageFile(image)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	asks, requests, err := os.Pipe()
	if err != nil {
		return nil, err
	}
	defer asks.Close()
	events, says, err := os.Pipe()
	if err != nil {
		requests.Close()
		return nil, err
	}
	defer says.Close()
	cmd := exec.Command(e.bin, append([]string{"debug", "/dev/fd/5"}, args...)...)
	// The descriptors 3, 4 and 5 of the engine.
	cmd.ExtraFiles = []*os.File{asks, says, file}
	return debugging(cmd, requests, events)
}
