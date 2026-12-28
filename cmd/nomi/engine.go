package main

// `nomi run` and `nomi test` on the Rust engine, under NOMI_ENGINE=rust
// (internal/rustengine). What the engine cannot do that this process's VM
// does is refused with a line that names it.

import (
	"fmt"
	"os"
	"strings"

	"github.com/nomi-language/nomi/internal/rustengine"
	"github.com/nomi-language/nomi/internal/vmcmd"
	"github.com/nomi-language/nomi/vmhost"
)

// chosenEngine is the engine NOMI_ENGINE names for `nomi <cmd>`, or nil for
// this process's VM. One that cannot be used ends the command.
func chosenEngine(cmd string) *rustengine.Engine {
	engine, err := rustengine.Chosen()
	if err != nil {
		fmt.Fprintf(os.Stderr, "nomi %s: %v\n", cmd, err)
		os.Exit(1)
	}
	return engine
}

// notOnTheEngine is the refusal of what, which the Rust engine does not do.
func notOnTheEngine(cmd, what string) error {
	return fmt.Errorf("nomi %s: the Rust engine does not support %s; unset %s to use it", cmd, what, rustengine.ChosenEnv)
}

// flagName is a flag as it is written, without its value.
func flagName(arg string) string {
	name, _, _ := strings.Cut(arg, "=")
	return name
}

// runFileOn is runFileVM on engine, and answers the exit status.
func runFileOn(engine *rustengine.Engine, path string, args []string) int {
	what := ""
	switch {
	case os.Getenv("NOMI_PROFILE") != "":
		what = "--profile"
	case isImageFilePath(path):
		what = "a compiled program (.nomic)"
	}
	if what != "" {
		fmt.Fprintln(os.Stderr, notOnTheEngine("run", what))
		return 1
	}
	absPath, err := programEntry("run", path)
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		return 1
	}
	p := vmcmd.Load(absPath, os.Stderr, nil)
	if p == nil {
		return 1
	}
	return vmcmd.RunWith(p, absPath, os.Stderr, func() error {
		image, err := p.EngineImage()
		if err != nil {
			return err
		}
		status, err := engine.Run(image, args)
		if err != nil || status == 0 {
			return err
		}
		// The engine has written why.
		return &vmhost.Exit{Code: status}
	})
}
