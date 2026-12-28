//go:build !unix

package rustengine

import "errors"

// Debug is refused where a process is given no descriptors beside its standard
// streams, which the engine's debugger is on.
func (e *Engine) Debug([]byte, []string) (*Debugging, error) {
	return nil, errors.New("the Rust engine debugs programs on Unix systems only")
}
