package rustengine

import (
	"errors"
	"fmt"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"runtime"
	"syscall"
)

const (
	// ChosenEnv names the engine that runs programs: "rust", or unset for
	// internal/vm.
	ChosenEnv = "NOMI_ENGINE"
	// BinaryEnv names the engine's binary.
	BinaryEnv = "NOMI_ENGINE_BIN"
)

// Engine is the Rust engine's binary.
type Engine struct{ bin string }

// Chosen is the engine NOMI_ENGINE names, or nil when it is unset or empty.
func Chosen() (*Engine, error) {
	switch name := os.Getenv(ChosenEnv); name {
	case "":
		return nil, nil
	case "rust":
		return find()
	default:
		return nil, fmt.Errorf("%s=%s names no engine; use %[1]s=rust, or leave it unset", ChosenEnv, name)
	}
}

// Unsupported is the refusal of what, which the engine does not do.
func Unsupported(what string) error {
	return fmt.Errorf("the Rust engine does not support %s; unset %s to use it", what, ChosenEnv)
}

// find is the binary NOMI_ENGINE_BIN names, else the nomi-engine beside this
// executable, else the one on PATH.
func find() (*Engine, error) {
	if named := os.Getenv(BinaryEnv); named != "" {
		at, err := exec.LookPath(named)
		if err != nil {
			return nil, fmt.Errorf("%s=%s: %w", BinaryEnv, named, errors.Unwrap(err))
		}
		return &Engine{at}, nil
	}
	name := binaryName("nomi-engine")
	if self, err := os.Executable(); err == nil {
		if beside, err := exec.LookPath(filepath.Join(filepath.Dir(self), name)); err == nil {
			return &Engine{beside}, nil
		}
	}
	if onPath, err := exec.LookPath(name); err == nil {
		return &Engine{onPath}, nil
	}
	return nil, fmt.Errorf("%s=rust: no %s beside nomi or on PATH; %s can name it", ChosenEnv, name, BinaryEnv)
}

func binaryName(name string) string {
	if runtime.GOOS == "windows" {
		return name + ".exe"
	}
	return name
}

// WithCompiler is the engine that has the compiler too, which a program that
// uses std::compiler needs: the nomi-engine-compiler beside e's binary.
func (e *Engine) WithCompiler() (*Engine, error) {
	dir, name := filepath.Dir(e.bin), binaryName("nomi-engine-compiler")
	at, err := exec.LookPath(filepath.Join(dir, name))
	if err != nil {
		return nil, fmt.Errorf("no %s in %s, which a program that uses std::compiler needs", name, dir)
	}
	return &Engine{at}, nil
}

// Binary is the path of the engine's binary, which runs the program of an
// image that vmrunner.Trailer closes after it.
func (e *Engine) Binary() string { return e.bin }

// Run runs the program of image with args, and answers its exit status. On a
// Unix system the engine takes this process's place, and Run returns only when
// that fails.
func (e *Engine) Run(image []byte, args []string) (int, error) { return e.run(image, args) }

// start runs the engine over this process's standard streams and answers its
// exit status, 128 and the signal's number when a signal ended it. SIGINT and
// SIGTERM go to the engine, so that this process outlives it. A terminal sends
// them to the engine too, which so may have one twice: it is to run what a
// signal ends at once, as it ends a run of tests.
func (e *Engine) start(args ...string) (int, error) {
	cmd := exec.Command(e.bin, args...)
	cmd.Stdin, cmd.Stdout, cmd.Stderr = os.Stdin, os.Stdout, os.Stderr
	signals := make(chan os.Signal, 2)
	signal.Notify(signals, os.Interrupt, syscall.SIGTERM)
	defer signal.Stop(signals)
	if err := cmd.Start(); err != nil {
		return 0, err
	}
	ended := make(chan struct{})
	defer close(ended)
	go func() {
		for {
			select {
			case s := <-signals:
				_ = cmd.Process.Signal(s)
			case <-ended:
				return
			}
		}
	}()
	err := cmd.Wait()
	var exit *exec.ExitError
	if err != nil && !errors.As(err, &exit) {
		return 0, err
	}
	if status, ok := cmd.ProcessState.Sys().(syscall.WaitStatus); ok && status.Signaled() {
		return 128 + int(status.Signal()), nil
	}
	return cmd.ProcessState.ExitCode(), nil
}
