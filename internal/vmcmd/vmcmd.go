// Package vmcmd is `nomi run <file>` and `nomi test <file>` on the VM, with
// their streams supplied by the caller.
//
// The CLI (vm_cmd.go) calls it with the process's own streams, loading the
// program first to send one that draws to the browser, and the golden
// recorders (internal/expectation's population tests, internal/irbuild's irbuild
// population) call it with buffers, so a golden record is what the command
// prints by construction rather than by a second copy of its routing.
package vmcmd

import (
	"context"
	"fmt"
	"io"
	"time"

	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/vmhost"
)

// Run is `nomi run <absPath> [args]` on the VM once the command's own guards
// (a `_test.nomi` file, a stdlib module) have passed. It answers the exit
// status the command exits with.
//
// handleSignals installs the process-wide signal handler, which only a CLI
// that owns the process may do. The run ends when ctx does
// (vmhost.Program.Run).
func Run(ctx context.Context, absPath string, stdout, stderr io.Writer, stdin io.Reader, args []string, handleSignals bool) int {
	p := Load(absPath, stderr, stdin)
	if p == nil {
		return 1
	}
	return RunLoaded(ctx, p, absPath, stdout, stderr, args, handleSignals)
}

// Load is the program `nomi run <absPath>` runs, reading stdin, or nil
// when it does not load, which it reports on stderr.
func Load(absPath string, stderr io.Writer, stdin io.Reader) *vmhost.Program {
	opts := []vmhost.Option{vmhost.WithErrorOutput(stderr), vmhost.WithInput(stdin), vmhost.WithWarnings(stderr)}
	// A program kept in the artifact cache runs without its files being
	// checked or lowered again.
	cache := vmhost.OpenCache(absPath)
	if p, ok := cache.Program(opts...); ok {
		return p
	}
	p, err := vmhost.Load(absPath, append(opts, vmhost.WithCache(cache))...)
	if err != nil {
		vmhost.WriteFailure(stderr, err)
		return nil
	}
	return p
}

// RunLoaded runs a loaded program's main as `nomi run` does, and answers
// the exit status.
func RunLoaded(ctx context.Context, p *vmhost.Program, absPath string, stdout, stderr io.Writer, args []string, handleSignals bool) int {
	return RunWith(p, absPath, stderr, func() error { return p.Run(ctx, stdout, args, handleSignals) })
}

// RunWith is RunLoaded with run in the place of the program's own Run. A
// program with no main, and one that draws (vmhost.Program.CheckRun), is
// refused.
func RunWith(p *vmhost.Program, absPath string, stderr io.Writer, run func() error) int {
	if err := p.RequireMain("run"); err != nil {
		fmt.Fprintf(stderr, "nomi run: %v\n", err)
		return 1
	}
	if refused := p.CheckRun("nomi run"); refused != nil {
		refused.Write(stderr)
		return 1
	}
	if err := run(); err != nil {
		if blocked, ok := vmhost.IsBlocked(err); ok {
			blocked.Write(stderr, vmhost.DisplayPath(absPath))
			return 1
		}
		vmhost.WriteFailure(stderr, err)
		return vmhost.ExitCode(err)
	}
	return 0
}

// Tester runs test files the way `nomi test` does, into one report.
type Tester struct {
	// Out is where output written outside every case goes (a task that
	// outlives its case): stdout in text mode, stderr in json mode, where
	// stdout carries only records. A case's own output is reported under it.
	Out io.Writer
	// Stderr is where a program's error output and warnings go.
	Stderr io.Writer
	Rep    *vmhost.TestReport
	Format vmhost.TestFormat
	// Stop, when set, ends the cases running when it ends (vmhost.WithStop).
	Stop context.Context
	// Timeout is how long each case may run before it is stopped and fails
	// (vmhost.Program.SetTestTimeout), or zero for no limit.
	Timeout time.Duration
	// Runs says which cases run when a stored pass holds their code
	// (vmhost.Program.UseStoredPasses): `--all` and `--changed`. A program
	// the artifact cache does not hold, a stdlib module's among them, runs
	// every case.
	Runs vmhost.RunPolicy
	// Reaching, when set, runs only the cases whose code reaches the
	// function there (vmhost.Program.SelectReaching): `--reaching`. A file
	// is then always loaded.
	Reaching *vmhost.TestLocation
}

// File runs one test file's cases into t.Rep, and answers how many cases the
// run accounted for. A file that fails to load accounts for none.
func (t *Tester) File(file string, opts vmhost.TestOptions) int {
	label := func(name string) string { return vmhost.TestName(file, name) }
	f, err := openTests(file, t.loadOptions())
	if err != nil {
		t.Rep.FailFile(file, err)
		return 0
	}
	// A file whose every selected case a stored pass of the kept program
	// answers is not loaded at all.
	if n, ok := t.counted(func() bool {
		return !f.std && t.Reaching == nil && f.cache.TestUnchanged(t.Rep, file, opts, label, t.Runs, t.Timeout, f.opts...)
	}); ok {
		return n
	}
	p, err := f.load()
	if err != nil {
		t.Rep.FailFile(file, err)
		return 0
	}
	if !f.std {
		p.UseStoredPasses(f.cache, t.Runs)
	}
	return t.test(p, file, opts, label)
}

// LoadTests is the program of a test file's cases as `nomi test` runs it,
// with its error output and warnings to stderr, and the directory a relative
// path of its std/fs calls is under, "" for the working directory.
func LoadTests(file string, stderr io.Writer) (*vmhost.Program, string, error) {
	f, err := openTests(file, (&Tester{Stderr: stderr}).loadOptions())
	if err != nil {
		return nil, "", err
	}
	p, err := f.load()
	return p, f.dir, err
}

// testFile is how a test file's cases are loaded.
type testFile struct {
	path string
	// std says the file is a stdlib module, which no cache keeps.
	std   bool
	cache *vmhost.Cache
	opts  []vmhost.Option
	// dir is the directory a relative path is under, "" for the working
	// directory.
	dir string
}

func openTests(file string, opts []vmhost.Option) (testFile, error) {
	_, _, std, err := frontend.StdlibFile(file)
	if err != nil || std {
		return testFile{path: file, std: std}, err
	}
	// A relative path a test's std/fs call takes is under its package root
	// (vmhost.TestDir), wherever `nomi test` runs.
	dir := vmhost.TestDir(file)
	return testFile{path: file, cache: vmhost.OpenCache(file), dir: dir,
		opts: append(opts, vmhost.WithFileSystem(vmhost.DiskFilesAt(dir)))}, nil
}

func (f testFile) load() (*vmhost.Program, error) {
	if f.std {
		// A stdlib module's cases are built in the module's own scope
		// against the cached stdlib lowering.
		return vmhost.LoadStdlib(f.path)
	}
	// A file kept in the artifact cache is tested without its files being
	// checked or lowered again (Run's reason).
	if p, ok := f.cache.Program(f.opts...); ok {
		return p, nil
	}
	return vmhost.Load(f.path, append(f.opts, vmhost.WithCache(f.cache))...)
}

func (t *Tester) loadOptions() []vmhost.Option {
	var opts []vmhost.Option
	if t.Stderr != nil {
		opts = append(opts, vmhost.WithErrorOutput(t.Stderr), vmhost.WithWarnings(t.Stderr))
	}
	if t.Stop != nil {
		opts = append(opts, vmhost.WithStop(t.Stop))
	}
	return opts
}

func (t *Tester) test(p *vmhost.Program, file string, opts vmhost.TestOptions, label func(string) string) int {
	n, _ := t.counted(func() bool {
		p.SetTestTimeout(t.Timeout, vmhost.TestTimeoutHint)
		if t.Reaching != nil {
			p.SelectReaching(*t.Reaching)
		}
		p.Test(t.Out, t.Rep, file, opts, label)
		return true
	})
	return n
}

// counted runs report, which reports a file's cases into t.Rep when it
// answers true, and answers how many cases it reported.
func (t *Tester) counted(report func() bool) (int, bool) {
	passed, failed := t.Rep.Counts()
	blocked := t.Rep.BlockedCount()
	if !report() {
		return 0, false
	}
	passed2, failed2 := t.Rep.Counts()
	return passed2 - passed + failed2 - failed + t.Rep.BlockedCount() - blocked, true
}
