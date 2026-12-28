package main

// `nomi run`, `nomi test` and `nomi build` on the Rust engine, under
// NOMI_ENGINE=rust (internal/rustengine). What the engine cannot do that the
// Go VM does is refused with a line that names it.

import (
	"bytes"
	"fmt"
	"io"
	"os"
	"slices"
	"strings"
	"time"

	"github.com/nomi-language/nomi/internal/runners"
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

// beyondTheEngine names a flag of `nomi test` that the Rust engine has no
// part in, or is "".
func beyondTheEngine(parsed testArgs) string {
	switch {
	case parsed.watch:
		return "--watch"
	case parsed.opts.LineSet:
		return "--line"
	case parsed.opts.Run != nil:
		return "--run"
	case parsed.reaching != nil:
		return "--reaching"
	case parsed.format == vmhost.TestFormatJSON:
		return "--format json"
	case parsed.runs == vmhost.RunChanged:
		return "--changed"
	}
	return ""
}

// buildBeyondTheEngine names an output of `nomi build` other than an
// executable for this platform, or is "".
func buildBeyondTheEngine(b buildArgs) string {
	switch {
	case b.web:
		return "--web"
	case b.noVM:
		return "--no-vm"
	case b.target != runners.HostTarget():
		return "--target " + b.target.String()
	}
	return ""
}

// programBeyondTheEngine names what a program reaches that the Rust engine
// has none of, or is "".
func programBeyondTheEngine(kept keptBuild) string {
	switch {
	case kept.UsesCompiler:
		return "a program that uses std::compiler"
	case slices.Contains(kept.Families, "wasm"):
		return "a program that uses std::wasm"
	}
	return ""
}

// testFilesOn runs every case of files on engine, each for at most limit when
// it is not zero, and the engine prints the report, with what this process's
// says of a file that does not load. It reads and writes no stored pass. An
// image holds no case that cannot run, so one ends the command.
func testFilesOn(engine *rustengine.Engine, files []string, limit time.Duration, rep *vmhost.TestReport, stderr io.Writer) error {
	tests, err := rustengine.NewTests()
	if err != nil {
		return fmt.Errorf("nomi test: %w", err)
	}
	defer tests.Close()
	for _, file := range files {
		var image []byte
		cases := 0
		p, dir, err := vmcmd.LoadTests(file, stderr)
		if err == nil {
			image, cases, err = p.TestImage()
		}
		_, blocked := vmhost.IsBlocked(err)
		switch {
		case blocked:
			vmhost.WriteFailLine(stderr, vmhost.DisplayPath(file), err)
			return notOnTheEngine("test", "a run with a file whose tests cannot all run")
		case err != nil:
			var report bytes.Buffer
			vmhost.NewTestReport(&report).FailFile(file, err)
			err = tests.AddFailed(report.Bytes())
		case cases > 0:
			err = tests.Add(image, vmhost.DisplayPath(file), dir)
		}
		if err != nil {
			return fmt.Errorf("nomi test: %w", err)
		}
	}
	if tests.Empty() {
		rep.Summary()
		return nil
	}
	status, err := engine.Test(tests, limit)
	switch {
	case err != nil:
		return fmt.Errorf("nomi test: %w", err)
	case status == 0:
		return nil
	case status == 1:
		return errTestsFailed
	}
	// The engine has written why there is no report.
	tests.Close()
	os.Exit(status)
	return nil
}
