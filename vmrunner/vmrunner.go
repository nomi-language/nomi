package vmrunner

import (
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"os"
	"strings"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/cldrdata"
	"github.com/nomi-language/nomi/internal/cpuprofile"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/stdio"
	"github.com/nomi-language/nomi/internal/stdphraseformat"
	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/rt"
)

// trailerMagic closes every built executable.
const trailerMagic = "NOMIEXE\x01"

// TrailerSize is the length of the trailer after the image.
const TrailerSize = 8 + 8 + len(trailerMagic)

// HostTable is a table of host adapters, as vmhost.HostTable.
type HostTable = vm.HostTable

// Trailer is the fixed tail of a built executable for an image of length n
// starting at offset.
func Trailer(offset, n int64) []byte {
	b := make([]byte, 0, TrailerSize)
	b = binary.LittleEndian.AppendUint64(b, uint64(offset))
	b = binary.LittleEndian.AppendUint64(b, uint64(n))
	return append(b, trailerMagic...)
}

// ErrNoImage is what ReadImage answers for an executable nothing was
// appended to: the bare runner.
var ErrNoImage = errors.New("no Nomi program is appended to this executable; " +
	"it is the nomi-vm `nomi build` appends one to")

// ReadImage reads the whole image `nomi build` added to the executable at
// path, its files region included: after its end for a native executable,
// or for a WebAssembly module as ReadWasmImage reads it. A runner opens its
// own with OpenImage, which reads only the code.
func ReadImage(path string) ([]byte, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	off, n, inline, err := imageRange(f)
	if err != nil || inline != nil {
		return inline, err
	}
	image := make([]byte, n)
	if _, err := f.ReadAt(image, off); err != nil {
		return nil, err
	}
	return image, nil
}

// OpenImage opens the image `nomi build` added to the executable at path,
// as a runner holds its own: it reads the code, and keeps the file open
// for the files region, mapped where the platform can (files.go). Close
// releases it.
func OpenImage(path string) (*Image, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	off, n, inline, err := imageRange(f)
	if err != nil || inline != nil {
		f.Close()
		if err != nil {
			return nil, err
		}
		// A wasip1 module's image is a data segment, read whole with the
		// module's sections.
		return imageFromBytes(inline, true)
	}
	im, err := openImageFile(f, off, n)
	if err != nil {
		f.Close()
		return nil, err
	}
	return im, nil
}

// imageRange finds the image in f: its offset and length, or for a wasip1
// module the image itself, read from its data segment.
func imageRange(f *os.File) (off, n int64, inline []byte, err error) {
	info, err := f.Stat()
	if err != nil {
		return 0, 0, nil, err
	}
	size := info.Size()
	head := make([]byte, len(wasmHeader))
	if k, _ := f.ReadAt(head, 0); IsWasm(head[:k]) {
		return wasmImageRange(f, size)
	}
	if size < int64(TrailerSize) {
		return 0, 0, nil, ErrNoImage
	}
	tail := make([]byte, TrailerSize)
	if _, err := f.ReadAt(tail, size-int64(TrailerSize)); err != nil {
		return 0, 0, nil, err
	}
	if string(tail[16:]) != trailerMagic {
		return 0, 0, nil, ErrNoImage
	}
	off = int64(binary.LittleEndian.Uint64(tail[0:8]))
	n = int64(binary.LittleEndian.Uint64(tail[8:16]))
	if off < 0 || n < 0 || off+n != size-int64(TrailerSize) {
		return 0, 0, nil, fmt.Errorf("the appended Nomi program's trailer is damaged (offset %d, length %d, file %d bytes)",
			off, n, size)
	}
	return off, n, nil, nil
}

// Option configures a runner.
type Option func(*config)

type config struct {
	hosts    []HostTable
	compiler func(root string) HostTable
	// lists are the lists the host holds the program to
	// (WithEffects, WithEffectsFrom).
	lists []heldList
	// stop is WithStop's context, or nil.
	stop context.Context
	// hostCalls is WithHostCalls' host, or nil.
	hostCalls *hostCalls
	// display is WithDisplay's screen, or nil.
	display stdcanvas.Display
	// files is WithFiles' file system, or nil.
	files stdio.Backend
}

// WithDisplay gives the program a screen to draw on, which std::canvas's
// show, run and animate reach: the canvas a page handed the program
// (display_js.go), or the tour's (cmd/nomi-draw).
func WithDisplay(d stdcanvas.Display) Option {
	return func(c *config) { c.display = d }
}

// WithFiles makes the program's std/fs calls reach files, an in-memory
// file system, rather than the build's default (internal/stdio): the
// tour's drawing runner gives each run its block's files
// (stdio.BlockMemory).
func WithFiles(files stdio.Backend) Option {
	return func(c *config) { c.files = files }
}

// WithStop bounds what a load or a run runs by ctx: the boot (Start, Boot,
// LoadProgram), Start's `main`, and the whole of Run's run. When ctx ends, a
// computing program stops at its next call, loop iteration or iteration
// element and a waiting one wakes, and the load or run answers ctx's error,
// as vmhost.WithStop and a vmhost run's context do. Tasks the boot or the
// run started stop with it. An Instance's later calls take their own
// context (Instance.Call, Instance.Main).
func WithStop(ctx context.Context) Option {
	return func(c *config) { c.stop = ctx }
}

// stopCtx is WithStop's context, or the background.
func (c *config) stopCtx() context.Context {
	if c.stop == nil {
		return context.Background()
	}
	return c.stop
}

// WithHosts adds host tables: an embedder's functions for the `host fn`
// declarations of the programs it runs.
func WithHosts(tables ...HostTable) Option {
	return func(c *config) { c.hosts = append(c.hosts, tables...) }
}

// WithCompiler binds std/compiler's hosts for the image's project root.
// nomi/vmrunner/compiler's Table is the one to pass.
func WithCompiler(table func(root string) HostTable) Option {
	return func(c *config) { c.compiler = table }
}

// Main runs the program appended to this executable with the process's own
// streams, arguments and signal handling, and exits with `nomi run`'s status.
//
// A runner nothing was appended to runs the image file its arguments or
// stdin hand it (RunBare). A js/wasm runner a page loaded to call the
// program's exported functions serves those calls instead (calls_js.go).
func Main(opts ...Option) {
	args := ProgramArgs()
	image, err := ownImage()
	if errors.Is(err, ErrNoImage) {
		os.Exit(RunBare(args, os.Stdout, os.Stderr, os.Stdin, true, err, opts...))
	}
	if err != nil {
		fmt.Fprintf(os.Stderr, "nomi: %v\n", err)
		os.Exit(1)
	}
	// A page's `run` hands the program its files and takes them back
	// (files_js.go), and may hand it a canvas to draw on (display_js.go);
	// elsewhere these do nothing.
	seedPageFiles()
	if d := pageDisplay(); d != nil {
		opts = append(opts[:len(opts):len(opts)], WithDisplay(d))
	}
	if serveCalls(image, opts) {
		return
	}
	stopProfile := cpuprofile.Start()
	code := RunImage(image, os.Stdout, os.Stderr, os.Stdin, args, true, opts...)
	stopProfile()
	returnPageFiles()
	os.Exit(code)
}

// ProgramArgs answers the program's arguments: os.Args after the runner's own
// name. A WASI runner may pass no argv at all, not even a name (Node's
// node:wasi does by default), so os.Args can be empty.
func ProgramArgs() []string {
	if len(os.Args) == 0 {
		return nil
	}
	return os.Args[1:]
}

// OwnImage answers the image `nomi build` added to this runner, held as Main
// holds it: its code read from the executable, whose files region stays in
// the file, or from a wasip1 module's own memory, or from a js/wasm
// module's nomi.image custom section. The wasip1 reactor
// (cmd/nomi-vm-reactor), which has no Main, reads its program with it. A
// runner with no program answers an error that is ErrNoImage.
func OwnImage() (*Image, error) { return ownImage() }

// Run decodes image, a whole image in memory (code and files region), and
// runs its `main` as `nomi run` does, and answers the exit status `nomi
// run` would exit with. handleSignals installs the process-wide signal
// handler, which only a caller that owns the process may do. The program
// reads its embedded files as copies, so image stays the caller's.
func Run(image []byte, stdout, stderr io.Writer, stdin io.Reader, args []string, handleSignals bool, opts ...Option) int {
	im, err := imageFromBytes(image, false)
	if err != nil {
		fmt.Fprintf(stderr, "nomi: the compiled program cannot be read: %v\n", err)
		return 1
	}
	return run(im, stdout, stderr, stdin, args, handleSignals, false, opts)
}

// RunImage is Run for an image a runner holds (OpenImage, OpenImageAt).
func RunImage(image *Image, stdout, stderr io.Writer, stdin io.Reader, args []string, handleSignals bool, opts ...Option) int {
	return run(image, stdout, stderr, stdin, args, handleSignals, false, opts)
}

// RunCompiled is Run for a compiled program (.nomic) a runner was handed:
// one with exported functions and no `fn main` was built for a host that
// calls them, so it exits 1 and says where it runs rather than exiting
// quietly. A page's js/wasm module runs such a program through Run, which
// runs nothing and exits 0.
func RunCompiled(image []byte, stdout, stderr io.Writer, stdin io.Reader, args []string, handleSignals bool, opts ...Option) int {
	im, err := imageFromBytes(image, false)
	if err != nil {
		fmt.Fprintf(stderr, "nomi: the compiled program cannot be read: %v\n", err)
		return 1
	}
	return run(im, stdout, stderr, stdin, args, handleSignals, true, opts)
}

// RunCompiledImage is RunCompiled for an image a runner holds
// (OpenImageFile).
func RunCompiledImage(image *Image, stdout, stderr io.Writer, stdin io.Reader, args []string, handleSignals bool, opts ...Option) int {
	return run(image, stdout, stderr, stdin, args, handleSignals, true, opts)
}

func run(image *Image, stdout, stderr io.Writer, stdin io.Reader, args []string, handleSignals, compiled bool, opts []Option) int {
	var cfg config
	for _, o := range opts {
		o(&cfg)
	}
	im, err := ir.DecodeImage(image.code)
	if err != nil {
		fmt.Fprintf(stderr, "nomi: the compiled program cannot be read: %v\n", err)
		return 1
	}
	if err := familyRefusal(im); err != nil {
		fmt.Fprintf(stderr, "nomi: %v\n", err)
		return 1
	}
	entry := im.EntryModule()
	hosts, err := cfg.bind(im, entry)
	if err != nil {
		fmt.Fprintf(stderr, "nomi: %v\n", err)
		return 1
	}
	if !im.HasMain {
		if compiled && len(im.Exports) > 0 {
			fmt.Fprintf(stderr, "nomi: %v. Load it into the reactor `nomi build-vm --reactor` writes\n", ErrNoMain)
			return 1
		}
		return 0
	}
	label := "main"
	if entry != nil {
		label = rt.DisplayPath(entry.Name())
	}
	mainFn := entryMain(entry)
	if mainFn == nil {
		WriteBlocked(stderr, label, []string{"[main] not retained"})
		return 1
	}
	var in *rt.Input
	if stdin != nil {
		in = rt.NewInput(stdin)
	}
	locales, err := localeData(im)
	if err != nil {
		fmt.Fprintf(stderr, "nomi: %v\n", err)
		return 1
	}
	m := cfg.machine(im, entry, image, hosts, locales, stdout, stderr)
	if in != nil {
		m = m.WithInput(in)
	}
	var boots []*ir.Symbol
	if boot := entry.Boot(); boot != nil {
		boots = append(boots, boot)
	}
	// `nomi build` refused a program the VM would block, so this is a
	// runner that does not match its image (a host table it lacks).
	if found := m.Unretained(vm.MainRoots(entry, mainFn), boots); len(found) > 0 {
		reasons := make([]string, len(found))
		for i, u := range found {
			reasons[i] = u.Reason()
		}
		WriteBlocked(stderr, label, reasons)
		return 1
	}
	ctx := cfg.stopCtx()
	if ctx.Done() != nil {
		m = m.StopOn(ctx)
	}
	// NOMI_PROFILE samples the run (internal/vm's profile.go) and reports
	// when it ends.
	m, finishProfile := vm.StartProfile(m, os.Getenv("NOMI_PROFILE"), stderr)
	failure, limit := vm.ProgramFailure(m.Main(ctx, args, handleSignals))
	finishProfile()
	if err := ctx.Err(); err != nil && failure != nil {
		// Stopped: whatever the run answered is the stop's doing.
		fmt.Fprintf(stderr, "nomi: the run was stopped: %v\n", err)
		return 1
	}
	if limit {
		WriteBlocked(stderr, label, []string{MachineLimit(failure)})
		return 1
	}
	if failure != nil {
		WriteFailure(stderr, failure)
		return vm.ExitCode(failure)
	}
	return 0
}

// machine is the machine a run and a boot of im open on entry: the
// program's code, hosts, locale data, phrases and embedded files, its
// output to stdout and stderr, and the screen and file system the runner
// was given.
func (cfg *config) machine(im ir.Image, entry *ir.Module, image *Image, hosts []HostTable, locales *cldrdata.Data, stdout, stderr io.Writer) *vm.Machine {
	m := vm.NewProgram(entry, im.Modules, stdout).WithHosts(hosts...).WithErrorOutput(stderr).WithLocaleData(locales).WithPhrases(phrases(im)).
		WithEmbeddedSource(newImageEmbedded(im.Files, image.files)).WithDisplay(cfg.display)
	if cfg.files != nil {
		m = m.WithFiles(cfg.files)
	}
	return m
}

// localeData is the CLDR data image carries (ir.Image.Locales), decoded:
// the only locale data a runner has, since it links none of its own. An
// image that carries none answers empty data, so a program that never
// reached locale data does not read some by accident.
func localeData(im ir.Image) (*cldrdata.Data, error) {
	if len(im.Locales) == 0 {
		return cldrdata.Empty(), nil
	}
	d, err := cldrdata.Decode(im.Locales)
	if err != nil {
		return nil, fmt.Errorf("the compiled program's locale data cannot be read: %v", err)
	}
	return d, nil
}

// phrases is the program's phrases: the tables its image carries, which
// are those of the phrases and nouns it reaches, and in a page the locale
// files it loads.
func phrases(im ir.Image) *stdphraseformat.Runtime {
	return stdphraseformat.NewRuntime(func() ([]string, []string) {
		return vm.PhraseTables(im.Modules, vm.ModuleFuncs(im.Modules), func(name string) bool { return name == vm.PhraseModule })
	}, localeFetcher())
}

func entryMain(entry *ir.Module) *ir.Func {
	if entry == nil {
		return nil
	}
	for _, f := range entry.Funcs() {
		if f.Name() == "main" && len(f.Params()) == 0 {
			return f
		}
	}
	return nil
}

// projectHosts is hosts as a machine binds them: std/compiler's table, first
// when withCompiler, as it is, and every other table, a project's or an
// embedder's, under its keys' project names (hostadapt.ProjectTable), so no
// key of theirs answers a std crossing.
func projectHosts(hosts []HostTable, withCompiler bool) []HostTable {
	out := make([]HostTable, 0, len(hosts))
	for i, t := range hosts {
		if withCompiler && i == 0 {
			out = append(out, t)
			continue
		}
		out = append(out, hostadapt.ProjectTable(t))
	}
	return out
}

// bind is the tables a machine for im binds, as projectHosts puts them:
// std/compiler's (WithCompiler) and the host's (WithHosts, and the one
// WithHostCalls answers through). It refuses an
// image whose host keys no table answers, and holds the program to the host's list
// (WithEffects) from everything a host can run (hostRoots).
func (cfg *config) bind(im ir.Image, entry *ir.Module) ([]HostTable, error) {
	var compiler HostTable
	var hosts []HostTable
	if cfg.compiler != nil {
		compiler = cfg.compiler(im.Root)
		hosts = append(hosts, compiler)
	}
	own := append([]HostTable{}, cfg.hosts...)
	supply := "pass one that does (vmrunner.WithHosts)"
	if cfg.hostCalls != nil {
		table, err := cfg.hostCalls.table(im, own)
		if err != nil {
			return nil, err
		}
		own = append(own, table)
		supply = "list its key in " + cfg.hostCalls.via
	}
	hosts = append(hosts, own...)
	if err := checkHostKeys(im.HostKeys, hosts, supply); err != nil {
		return nil, err
	}
	roots, boots := hostRoots(im, entry)
	if err := cfg.hold(im, entry, roots, boots, own, compiler); err != nil {
		return nil, err
	}
	return projectHosts(hosts, compiler != nil), nil
}

// hostRoots is everything a host can run in im: main and its failure
// renderer, each exported function with its argument decoders and result
// encoder, the conversions a JSON host's call of a `host fn` runs
// (WithHostCalls), and the entry's boot.
func hostRoots(im ir.Image, entry *ir.Module) ([]*ir.Func, []*ir.Symbol) {
	if entry == nil {
		return nil, nil
	}
	var roots []*ir.Func
	if mainFn := entryMain(entry); im.HasMain && mainFn != nil {
		roots = vm.MainRoots(entry, mainFn)
	}
	for _, x := range im.Exports {
		roots = append(roots, x.Func, x.Encode)
		for _, p := range x.Params {
			roots = append(roots, p.Decode)
		}
	}
	for _, h := range im.HostFns {
		roots = append(roots, h.Decode)
		for _, p := range h.Params {
			roots = append(roots, p.Encode)
		}
	}
	var boots []*ir.Symbol
	if boot := entry.Boot(); boot != nil {
		boots = append(boots, boot)
	}
	return nonNil(roots), boots
}

// checkHostKeys requires every host key the image names (a user file's
// `host fn`) to be answered by one of the runner's tables, so a runner
// without the function says so before the program runs; supply says how
// its host supplies one.
func checkHostKeys(keys []string, tables []HostTable, supply string) error {
	if len(keys) == 0 {
		return nil
	}
	have, err := hostadapt.TableKeys(tables...)
	if err != nil {
		return err
	}
	for _, k := range keys {
		if !have[k] {
			return fmt.Errorf("no host table of this runner answers %s, a `host fn` the program declares; %s", k, supply)
		}
	}
	return nil
}

// WriteBlocked prints the report for a program the VM cannot run for a
// reason that has no source diagnostic (a host function a runner lacks, a
// machine limit): one `BLOCKED <label> <reason>` line per reason, then a
// closing line. A body the compiler could not lower is reported by
// vmhost.Blocked.Write as `nomi check` reports it, before anything is built.
func WriteBlocked(w io.Writer, label string, reasons []string) {
	for _, reason := range reasons {
		fmt.Fprintf(w, "BLOCKED %s %s\n", label, reason)
	}
	fmt.Fprintln(w, "the VM cannot run this program")
}

// MachineLimit is the reason a report gives for a run a machine limit
// stopped (a BLOCKED line's, a blocked case's), from the limit's error.
func MachineLimit(err error) string {
	return "[vm] machine limit: " + err.Error()
}

// BlockedText is the text of a program the VM cannot run for reasons that
// have no source diagnostic, one reason a line under its heading.
func BlockedText(reasons []string) string {
	return "the VM cannot run this program:\n  " + strings.Join(reasons, "\n  ")
}

// FormatFailure is a program's failure as plain, uncolored text with no
// trailing newline, for a host that shows it in its own UI: the tour's
// page, for a run of the compiler's (vmhost.FormatFailure) and of its
// drawing runner's (an Instance's Main).
func FormatFailure(err error) string {
	var rf *runFailure
	if errors.As(err, &rf) && rf.limit {
		return BlockedText([]string{MachineLimit(rf.err)})
	}
	var exit *vm.Exit
	if errors.As(err, &exit) {
		// The message the program prints, then the status it exits with,
		// which a page has no other way to show.
		status := fmt.Sprintf("exit status %d", exit.Code)
		if exit.Message == "" {
			return status
		}
		return exit.Message + "\n" + status
	}
	var assertionErr *rt.AssertionFailure
	if errors.As(err, &assertionErr) {
		return rt.FormatAssertionFailure(assertionErr)
	}
	var earlyErr *rt.EarlyReturnFailure
	if errors.As(err, &earlyErr) {
		return rt.FormatEarlyReturnFailure(earlyErr)
	}
	if rf != nil {
		return rf.err.Error()
	}
	return err.Error()
}

// WriteFailure renders a program's failure as `nomi run` prints it:
// diagnostics with their source lines, an assertion failure with its
// operands and stages, anything else as its text.
func WriteFailure(w io.Writer, err error) {
	var exit *vm.Exit
	if errors.As(err, &exit) {
		// `Err(Exit{...})` from main: its message alone, and nothing when
		// it is empty.
		if exit.Message != "" {
			fmt.Fprintln(w, exit.Message)
		}
		return
	}
	var rd rt.Renderer
	if errors.As(err, &rd) {
		rd.Render(w)
		return
	}
	var assertionErr *rt.AssertionFailure
	if errors.As(err, &assertionErr) {
		rt.WriteAssertionFailure(w, assertionErr)
		return
	}
	fmt.Fprintln(w, err)
}
