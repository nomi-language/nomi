//go:build js && wasm

// Command nomi-wasm exposes Nomi to the browser. Built with GOOS=js
// GOARCH=wasm, it registers these global functions:
//
//	nomiRun(source, mode?, goal?, later?) -> { output, error, stage } // run a program on the VM
//	nomiBuildPicture(source) -> { key, image, files, dir, tests, sound } | { output, error, stage } // a program that draws or sounds, for the drawing runner
//	nomiPictureEnd(key, output?, stopped?) -> { output, error, stage } // its tests, after its main ran there
//	nomiRunStdlibTest(module, body, context) -> { output, error, stage }
//	nomiTool(source, module, name) -> { output, error, stage, source, files } // `nomi tool` in a block's project
//	nomiFormat(source)          -> { output: string, error: string } // format source
//	nomiFormatTestBody(source)  -> { output: string, error: string }
//	nomiSemTokens(source)       -> string (JSON {tokens, frame})     // semantic tokens and frame lines
//	nomiHover(source, line, col) -> string (markdown)               // LSP hover
//	nomiHoverIn(source, file, line, col) -> string (markdown)       // hover in one tab of a multi-file source
//	nomiSemTokensIn(source, ...files) -> string (JSON {tokens, frame}, each {file: ...}) // per tab
//	nomiCompleteIn(source, file, line, col) -> string (JSON {items, cut}) // completions in one tab
//
// both running entirely client-side — the engine behind an interactive language
// tour (no server). The stdlib is //go:embed'd into the binary, so
// `import std::io` and friends work in the browser with no filesystem.
//
// A program that draws on the page's canvas does not run here. This
// module's heap holds the compiler's state, about 300 MB with the stdlib's,
// and a js/wasm program has one thread, so each collection the running
// program caused would mark all of it and hold the program's frames for a
// third of a second. The page's worker runs it in the drawing runner
// (cmd/nomi-draw), a second, small module with no front end:
// nomiBuildPicture compiles the block to the image `nomi build` would
// append to a runner (vmhost.Program.RunImage) and hands it over, with the
// files the block starts with, and keeps the program until the run has
// ended, when nomiPictureEnd runs its tests as nomiRun runs a block's
// tests after its main.
//
// The page asks for a block's tokens, whose effect marks need the block
// checked and lowered, just before it runs or builds the block. One load
// serves both: the compiler keeps the block it loaded last until a run
// takes its program or another source is loaded (blocks, in blocks.go).
//
//	GOOS=js GOARCH=wasm go build -o nomi.wasm ./cmd/nomi-wasm
//
// The tour runs the Rust module (rust/nomi-web), not this one, whose answers
// the Rust one's are compared with. A build with the std bundle embedded
// (internal/irbuild/stdbundlegen) is what a page would load.
package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"runtime/debug"
	"strings"
	"sync"
	"syscall/js"

	"github.com/nomi-language/nomi/internal/analysis"
	nomiformat "github.com/nomi-language/nomi/internal/format"
	"github.com/nomi-language/nomi/internal/highlight"
	"github.com/nomi-language/nomi/internal/hoverdoc"
	"github.com/nomi-language/nomi/internal/semtokens"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/tourpackages"
	"github.com/nomi-language/nomi/internal/virtualproject"
	"github.com/nomi-language/nomi/std"
	"github.com/nomi-language/nomi/vmhost"
)

// projectDir is where a source that names modules is written as its files
// for the front end to read (vmhost.LoadMarked): a directory of the
// in-memory file system a worker gives Go (go-memfs.js).
const projectDir = "/tour"

// A run's stage names where it failed, so the page can tell a program that
// did not compile from one that stopped while it ran: stageCompile when
// checking or lowering refused it (error is the diagnostics, and output
// holds no program output), stageRun when it stopped running (a trap, a
// failed `try` in main, an exit with a status; error is that failure, after
// the output), and stageTests when only its tests failed (error is their
// report). It is "" when nothing failed, and for a failure of the runtime
// itself (a recovered panic).
const (
	stageCompile = "compile"
	stageRun     = "run"
	stageTests   = "tests"
)

// run executes args[0] as a Nomi program and returns a JS object
// `{ output, error, stage }`. error is "" on success. args[1] is the run's
// mode. With none it runs main and then the tests. With "tests" it runs
// the tests alone, as a Check of a lesson that draws and has tests runs
// it: its main would wait for a screen the run has none of. With "frame"
// it runs main on the recording screen of every tour run (runForFrame),
// and the answer also holds `frame`, `matches` and `difference`, measured
// against the goal: args[2], the goal's first frame as text, and args[3],
// its later frame or "" for a goal whose program has ended by then.
func run(this js.Value, args []js.Value) any {
	if len(args) < 1 {
		return result("", "no source provided")
	}
	str := func(i int) string {
		if len(args) > i && args[i].Type() == js.TypeString {
			return args[i].String()
		}
		return ""
	}
	switch str(1) {
	case "tests":
		return runSource(args[0].String(), new(bytes.Buffer), nil, false)
	case "frame":
		return runForFrame(args[0].String(), str(2), str(3))
	}
	return runSource(args[0].String(), new(bytes.Buffer), nil, true)
}

// runForFrame runs src, its main and then its tests, on the screen every
// recorded run of a tour block draws on (stdcanvas.TourScreen), watched to
// its tick of TourTicks, and adds to runSource's answer how what src
// showed (its first frame, an empty frame for none, and its frame at that
// tick) compares with the goal, given as its first and later frames' text
// (stdcanvas.Judge). The page runs a goal lesson so only in a browser that
// cannot draw; one that can compares the drawing run (cmd/nomi-draw).
func runForFrame(src, first, later string) any {
	goal, err := stdcanvas.ParseGoal(first, later)
	if err != nil {
		return result("", err.Error())
	}
	screen := stdcanvas.NewWatch(stdcanvas.TourScreen(), stdcanvas.TourTicks)
	res := runSource(src, new(bytes.Buffer), screen, true).(map[string]any)
	yours, _ := screen.Seen()
	for k, v := range stdcanvas.Judge(goal, yours).Answer(yours.First) {
		res[k] = v
	}
	return res
}

// runSource loads src, a block, its tests included, runs its main when
// runMain is set and then its tests, and answers `{ output, error, stage
// }`. What the program writes, to standard output and standard error, and
// its tests' report go to buf, an empty buffer, and output is what buf
// holds at the end. With screen the program draws on it
// (vmhost.WithDisplay).
func runSource(src string, buf *bytes.Buffer, screen vmhost.Display, runMain bool) (res any) {
	defer func() {
		if r := recover(); r != nil {
			res = result(buf.String(), fmt.Sprintf("%v", r))
		}
	}()
	p, hasTests, failure := load(src, buf, screen, true)
	if failure != nil {
		return failure
	}
	stopped := ""
	if runMain {
		if err := p.Run(context.Background(), buf, nil, false); err != nil {
			stopped = formatRunError(err)
		}
	}
	return finish(p, hasTests, buf, stopped)
}

// load loads src, a block, for a run whose output and standard error go to
// buf, drawing on screen when it is not nil, and answers the program and
// whether it has tests, or the run's answer when it does not compile. With
// tests unset, the test files LoadMarked leaves for their first use are
// not loaded yet: finish loads them before it runs the tests, and the
// program's main does not run here. The program is the one the block's
// marks were read from when that was the last source loaded
// (blocks.program).
func load(src string, buf *bytes.Buffer, screen vmhost.Display, tests bool) (*vmhost.Program, bool, any) {
	// A block whose nomi.toml names a package the tour links (`sqlite = {
	// dir = "tour_packages/sqlite" }`) gets the package's files there
	// (tourpackages.Source).
	src, err := tourpackages.Source(src)
	if err != nil {
		return nil, false, failed("", err.Error(), stageCompile)
	}

	// Multi-file convention: `// FILE: <name>` markers split the source
	// into files (an optional `// FILE: nomi.toml` manifest, catalogs,
	// data files, and with a [dependencies] table modules of its own); with no markers
	// the input is a single-file program named "main" (vmhost.LoadMarked).
	// The VM runs the block: one front-end pass and one IR lowering serve
	// its marks, the program and its tests.
	// Standard error is shown in the output panel, interleaved with
	// standard output as a terminal shows them. The block's data files
	// (`// FILE: notes.txt`) seed an in-memory file system of its own, which
	// its std/fs calls reach, so every run starts from the files the block
	// shows.
	opts := []vmhost.Option{vmhost.WithErrorOutput(buf)}
	if screen != nil {
		opts = append(opts, vmhost.WithDisplay(screen))
	}
	p, hasTests, err := kept.program(src, tests, opts...)
	if err == nil && tests {
		err = p.LoadTests()
	}
	if err != nil {
		return nil, false, failed("", err.Error(), stageCompile)
	}
	return p, hasTests, nil
}

// finish runs p's tests when it has them, after its main, which wrote buf
// and stopped as stopped says ("" for a main that returned, or none run),
// and answers the run: `{ output, error, stage }`, output what buf holds
// then, the tests' report included. A test file that does not load
// (vmhost.Program.LoadTests) answers its error as a block that does not
// compile, as load answers it.
func finish(p *vmhost.Program, hasTests bool, buf *bytes.Buffer, stopped string) any {
	report := ""
	if hasTests {
		if err := p.LoadTests(); err != nil {
			return failed("", err.Error(), stageCompile)
		}
		report = vmhost.CaseReport(p.Cases(buf, vmhost.TestOptions{}))
		if !strings.Contains(report, "test result: FAILED") && !strings.Contains(report, "test result: BLOCKED") {
			if report != "" {
				fmt.Fprintln(buf, report)
			}
			report = ""
		}
	}
	switch {
	case stopped != "":
		// The stop closes what the page shows: a failed tests' report
		// comes before it, with the output.
		if report != "" {
			fmt.Fprintln(buf, report)
		}
		return failed(buf.String(), stopped, stageRun)
	case report != "":
		return failed(buf.String(), report, stageTests)
	}
	return result(buf.String(), "")
}

// pictures are the programs that draw whose image the page's drawing
// runner runs, each by its key until the run ends (pictureEnd), when its
// tests run on this module's lowering. A program here is not among the
// blocks kept, and one without tests is not here.
var pictures = map[int]*vmhost.Program{}

// pictureKey is the key of the last picture buildPicture made.
var pictureKey int

// buildPicture loads args[0], a block that draws or hands the page one
// sound, as nomiRun loads one but for the test files LoadMarked leaves for
// their first use, which wait for the run's end (finish), and answers what
// the drawing runner (cmd/nomi-draw) runs it from:
//
//	{ key, image, files, dir, tests, sound }
//
// image, a Uint8Array, is the program's image (vmhost.Program.RunImage),
// files the data files the block starts with, by their paths from its
// root, each a Uint8Array, dir the project's directory under that root,
// "" but in a block of sibling projects (stdio.BlockMemory), tests
// whether the program has tests, and sound whether it hands its screen a
// sound alone (std::sound's `play`) and draws nothing
// (vmhost.Program.Presents), which the page shows as a sound and not a
// picture. The page passes key to nomiPictureEnd
// once the run has ended. A block that does
// not compile, has no main or cannot run on the drawing runner gets the
// run's answer instead, `{ output, error, stage }`, as nomiRun answers it.
func buildPicture(this js.Value, args []js.Value) (res any) {
	buf := new(bytes.Buffer)
	defer func() {
		if r := recover(); r != nil {
			res = result(buf.String(), fmt.Sprintf("%v", r))
		}
	}()
	if len(args) < 1 {
		return result("", "no source provided")
	}
	p, hasTests, failure := load(args[0].String(), buf, nil, false)
	if failure != nil {
		return failure
	}
	if !p.HasMain() {
		return finish(p, hasTests, buf, "")
	}
	image, usesCompiler, err := p.RunImage()
	if err == nil && usesCompiler {
		err = errors.New("a program that draws on this page cannot use std::compiler")
	}
	if err != nil {
		return finish(p, hasTests, buf, formatRunError(err))
	}
	// The block's own data files, as LoadMarked seeds a run's: the source
	// it reads them from is the one with the tour's packages attached.
	src, _ := tourpackages.Source(args[0].String())
	project, err := virtualproject.FromMarkedSource(src)
	if err != nil {
		return finish(p, hasTests, buf, err.Error())
	}
	files := map[string]any{}
	for name, data := range vmhost.DataFileBytes(project.DataFiles) {
		files[name] = jsBytes(data)
	}
	pictureKey++
	if hasTests {
		pictures[pictureKey] = p
	}
	draws, sound := p.Presents()
	return map[string]any{"key": pictureKey, "image": jsBytes(image), "files": files, "dir": project.Dir, "tests": hasTests, "sound": sound && !draws}
}

// pictureEnd ends the run of picture args[0] (buildPicture's key): it
// loads the program's test files buildPicture left and runs its tests, as
// runSource runs them after a main that wrote args[1] and stopped as
// args[2] says ("" for a main that returned), and answers the run as
// nomiRun does: a test file that does not compile as a block that does
// not. With the key alone it answers nothing: a run the drawing runner did
// not end.
func pictureEnd(this js.Value, args []js.Value) (res any) {
	if len(args) < 1 {
		return nil
	}
	key := args[0].Int()
	p := pictures[key]
	delete(pictures, key)
	if len(args) < 3 {
		return nil
	}
	buf := bytes.NewBufferString(args[1].String())
	defer func() {
		if r := recover(); r != nil {
			res = result(buf.String(), fmt.Sprintf("%v", r))
		}
	}()
	return finish(p, p != nil, buf, args[2].String())
}

// jsBytes is data as a Uint8Array.
func jsBytes(data []byte) js.Value {
	arr := js.Global().Get("Uint8Array").New(len(data))
	js.CopyBytesToJS(arr, data)
	return arr
}

// tool runs `nomi tool <args[1]> <args[2]>` in the project of args[0], a
// block that imports a module the tour links (vmhost.ToolMarked), and
// returns `{ output, error, source, files }`: what the tool printed, its
// failure, the block's source with each of its files the tool changed put
// in, and those files by path (a ```nomi-run tool:<package>/<name> block,
// whose run follows with the source). A file the tool wrote among the
// attached modules' is left out.
func tool(this js.Value, args []js.Value) (res any) {
	var buf bytes.Buffer
	defer func() {
		if r := recover(); r != nil {
			res = result(buf.String(), fmt.Sprintf("%v", r))
		}
	}()
	if len(args) < 3 {
		return result("", "source, module and tool name required")
	}
	src := args[0].String()
	attached, err := tourpackages.Source(src)
	if err != nil {
		return failed("", err.Error(), stageCompile)
	}
	written, err := vmhost.ToolMarked(attached, projectDir, args[1].String(), args[2].String(), &buf, vmhost.WithErrorOutput(&buf))
	if err != nil {
		if vmhost.LoadFailed(err) {
			return failed("", err.Error(), stageCompile)
		}
		return failed(buf.String(), formatRunError(err), stageRun)
	}
	files := map[string]any{}
	for name, text := range written {
		files[name] = text
	}
	return map[string]any{
		"output": buf.String(),
		"error":  "",
		"source": vmhost.ReplaceSections(src, written),
		"files":  files,
	}
}

// formatSrc formats args[0] and returns `{ output, error }`.
func formatSrc(this js.Value, args []js.Value) (res any) {
	defer func() {
		if r := recover(); r != nil {
			res = result("", fmt.Sprintf("%v", r))
		}
	}()
	if len(args) < 1 {
		return result("", "no source provided")
	}
	out, err := nomiformat.Format(args[0].String())
	if err != nil {
		return result("", err.Error())
	}
	return result(out, "")
}

// formatTestBody formats args[0], a reference-page editor's body, as `nomi
// fmt` formats it in the `//!` prompt the page rendered it from.
func formatTestBody(this js.Value, args []js.Value) (res any) {
	defer func() {
		if r := recover(); r != nil {
			res = result("", fmt.Sprintf("%v", r))
		}
	}()
	if len(args) < 1 {
		return result("", "no source provided")
	}
	out, err := nomiformat.FormatAttachedTestBody(args[0].String())
	if err != nil {
		return result("", err.Error())
	}
	return result(out, "")
}

// runStdlibTestBody executes an editable stdlib reference snippet on the VM,
// as the body of one `test "reference"` appended to the embedded stdlib module
// that produced it (vmhost.StdlibReference): the case is built in the module's
// own scope against the cached stdlib lowering, as `nomi test <std file>`
// builds the module's `//!` prompts.
func runStdlibTestBody(this js.Value, args []js.Value) (res any) {
	var buf bytes.Buffer
	defer func() {
		if r := recover(); r != nil {
			res = result(buf.String(), fmt.Sprintf("%v", r))
		}
	}()
	if len(args) < 2 {
		return result("", "module and test body required")
	}
	context := ""
	if len(args) >= 3 {
		context = args[2].String()
	}
	cases, err := vmhost.StdlibReference(args[0].String(), args[1].String(), context, &buf)
	if err != nil {
		return failed("", err.Error(), stageCompile)
	}
	report := vmhost.CaseReport(cases)
	if strings.Contains(report, "test result: FAILED") || strings.Contains(report, "test result: BLOCKED") {
		return failed(buf.String(), report, stageTests)
	}
	if report != "" {
		fmt.Fprintln(&buf, report)
	}
	return result(buf.String(), "")
}

func formatRunError(err error) string { return vmhost.FormatFailure(err) }

// semToken is the JSON shape the browser highlighter consumes for the semantic
// overlay layer. Line and Col are 1-based; Col and Len count UTF-16 code
// units, as the browser indexes the source string. Effect marks a token
// where the code has effects, as a hover there says
// (hoverdoc.MarkReaching), which the page draws bold.
type semToken struct {
	Line   int    `json:"line"`
	Col    int    `json:"col"`
	Len    int    `json:"len"`
	Type   string `json:"type"`
	Effect bool   `json:"effect,omitempty"`
}

// semTokensOf is toks in the JSON shape the browser reads.
func semTokensOf(toks []semtokens.Token) []semToken {
	out := make([]semToken, 0, len(toks))
	for _, t := range toks {
		out = append(out, semToken{Line: t.Line, Col: t.Col, Len: t.Length, Type: t.Type, Effect: t.Effect})
	}
	return out
}

// semAnswer is what nomiSemTokens answers for a source, and
// nomiSemTokensIn for its tabs, each by its file name: the tokens the
// browser overlays on tree-sitter's syntactic highlighting, and the frame
// lines a ```nomi-run frame block draws muted (highlight.FrameLines), null
// for a file that does not parse.
type semAnswer[T, F any] struct {
	Tokens T `json:"tokens"`
	Frame  F `json:"frame"`
}

// noSem is semTokensSrc's answer when it has none.
const noSem = `{"tokens":[],"frame":null}`

// semTokensSrc returns the analyzer's semantic tokens for args[0] and its
// frame lines as JSON (semAnswer), with the tokens that have effects
// marked from what a hover there reads (reachedOf).
func semTokensSrc(this js.Value, args []js.Value) (res any) {
	defer func() {
		if recover() != nil {
			res = noSem
		}
	}()
	if len(args) < 1 {
		return noSem
	}
	src := args[0].String()
	toks := highlight.SemanticTokens(src, std.Shared(), reachedOf(src), highlight.InFile(highlight.SingleFile))
	frame, _ := highlight.FrameLines(src)
	data, err := json.Marshal(semAnswer[[]semToken, []int]{Tokens: semTokensOf(toks), Frame: frame})
	if err != nil {
		return noSem
	}
	return string(data)
}

// hoverSrc returns the hover markdown for the symbol at (line, col) — both
// 1-based, col in UTF-16 code units as the browser counts — in args[0], or
// "" if there's nothing to show. It runs the same
// renderer the LSP runs (internal/hoverdoc) over the same analysis the LSP
// builds for a single pathless buffer (highlight.Analyze, which builds the
// project). It does not call lsp.HoverAt — the LSP framework is deliberately
// out of this binary — and the agreement with Zed holds only for a snippet:
// there are no sibling files here and no filesystem to read them from. A
// call's hover ends with the effects it has, as the LSP's
// does (reachedOf, hoverdoc.AppendReach).
func hoverSrc(this js.Value, args []js.Value) (res any) {
	defer func() {
		if recover() != nil {
			res = ""
		}
	}()
	if len(args) < 3 {
		return ""
	}
	src := args[0].String()
	fa, nodes := highlight.AnalyzeNodes(src, std.Shared())
	if fa == nil {
		return ""
	}
	line := args[1].Int()
	return hoverdoc.AtReaching(fa, nodes, src, analysis.Pos{Line: line, Col: highlight.ByteCol(src, line, args[2].Int())}, reachedOf(src), highlight.InFile(highlight.SingleFile))
}

// kept is what this module keeps of the sources the page asks about.
var kept = newBlocks(projectDir)

// reachedOf is each effect call the program of src, a block, reaches,
// and each function that can reach one, with the line a hover there ends
// with and the token the page marks (blocks.reached,
// hoverdoc.AppendReach, hoverdoc.MarkReaching), as the language server
// shows them; in a block that does not compile, those of the functions and
// tests that check, and nil when an error is outside every one of them.
func reachedOf(src string) []vmhost.ReachedCall { return kept.reached(src) }

// lastProgram is the analysis of the last multi-file source nomiHoverIn or
// nomiSemTokensIn was asked about. A run asks for the source's tokens and
// every hover after it asks about the same source, so one analysis serves
// them all until the visitor edits a tab.
var lastProgram struct {
	source string
	prog   *highlight.Program
}

// programOf answers the whole-program analysis of a multi-file source,
// built as nomiRun builds the program: every tab, nomi.toml, the catalogs
// and the modules the tour links that it imports included.
func programOf(src string) *highlight.Program {
	if lastProgram.prog == nil || lastProgram.source != src {
		lastProgram.source = src
		// A source Source refuses is analyzed as it is, so its tabs still
		// highlight; the run reports the refusal.
		attached, _ := tourpackages.Source(src)
		lastProgram.prog = highlight.AnalyzeProgram(attached, projectDir, std.Shared())
	}
	return lastProgram.prog
}

// hoverInSrc is hoverSrc for one tab of a multi-file source (args[0], the
// tabs stitched with `// FILE:` markers): the hover markdown at (args[2],
// args[3]) in the file args[1] names, positions counted in that file's own
// text as hoverSrc counts them. The file is analyzed as part of the whole
// program, so a name it imports from another tab resolves.
func hoverInSrc(this js.Value, args []js.Value) (res any) {
	defer func() {
		if recover() != nil {
			res = ""
		}
	}()
	if len(args) < 4 {
		return ""
	}
	return programOf(args[0].String()).HoverIn(args[1].String(), args[2].Int(), args[3].Int(), reachedOf(args[0].String()))
}

// completer answers nomiCompleteIn from a document manager it keeps, with
// the blocks it is asked about written under completeDir, a directory of
// its own, so a run or a hover writing projectDir never changes the files
// its analyses read.
var completer = highlight.NewCompleter(completeDir)

// completeDir is where completer writes a block's files.
const completeDir = "/tour-complete"

// completeInSrc answers the completions at (args[2], args[3]) in the tab
// args[1] names of a multi-file source (args[0]), positions counted as
// hoverInSrc counts them, as JSON (highlight.Completions): `{ items: [{
// label, kind, detail, doc, insert, from, to }], cut }`, the items in the
// language server's order, at most highlight.MaxCompletions, cut when
// there were more; from and to are 0-based UTF-16 offsets into the
// cursor's line, the text insert replaces. The text is usually mid-edit,
// and is analyzed as the language server analyzes a document's, so a
// source that does not parse still answers (highlight.Completer).
func completeInSrc(this js.Value, args []js.Value) (res any) {
	const none = `{"items":[],"cut":false}`
	defer func() {
		if recover() != nil {
			res = none
		}
	}()
	if len(args) < 4 {
		return none
	}
	attached, _ := tourpackages.Source(args[0].String())
	data, err := json.Marshal(completer.CompleteIn(attached, args[1].String(), args[2].Int(), args[3].Int()))
	if err != nil {
		return none
	}
	return string(data)
}

// semTokensInSrc answers the semantic tokens and frame lines of every Nomi
// tab of a multi-file source (args[0]) as JSON (semAnswer), each an object
// from the tab's file name (args[1..], `cart.nomi`) to its tokens or its
// lines, positions in the tab's own text, the tokens marked as
// semTokensSrc marks them.
func semTokensInSrc(this js.Value, args []js.Value) (res any) {
	const none = `{"tokens":{},"frame":{}}`
	defer func() {
		if recover() != nil {
			res = none
		}
	}()
	if len(args) < 1 {
		return none
	}
	prog := programOf(args[0].String())
	reached := reachedOf(args[0].String())
	out := semAnswer[map[string][]semToken, map[string][]int]{Tokens: map[string][]semToken{}, Frame: map[string][]int{}}
	for _, name := range args[1:] {
		out.Tokens[name.String()] = semTokensOf(prog.SemanticTokensIn(name.String(), reached))
		out.Frame[name.String()] = prog.FrameLinesIn(name.String())
	}
	data, err := json.Marshal(out)
	if err != nil {
		return none
	}
	return string(data)
}

// warmOnce lowers the whole standard library, which every run's lowering
// reads (vmhost.Warm). The page shows a block's recorded output and asks only
// for its semantic tokens and hovers until the reader edits it, and those
// need the block's own analysis and lowering (reachedOf), not the whole
// standard library's, so its lowering waits for the first run: the
// worker calls nomiWarm before it posts that run's start, inside the load
// allowance (LOAD_BUDGET_MS) and outside the run's own budget.
var warmOnce sync.Once

func warm(this js.Value, args []js.Value) any {
	warmOnce.Do(vmhost.Warm)
	return nil
}

func result(output, errStr string) any {
	return map[string]any{"output": output, "error": errStr}
}

// failed is a run's answer when it failed at stage (stageCompile, stageRun
// or stageTests).
func failed(output, errStr, stage string) any {
	return map[string]any{"output": output, "error": errStr, "stage": stage}
}

// softMemoryLimit is the heap the collector aims to stay under in a page
// that sets no GOMEMLIMIT. A wasm memory never shrinks and is capped at
// 1 GiB here, and with the default target (twice the live heap) a run of
// many programs in one page grew past the cap between collections; under
// this limit the same run peaks near 700 MiB.
const softMemoryLimit = 700 << 20

func main() {
	if os.Getenv("GOMEMLIMIT") == "" {
		debug.SetMemoryLimit(softMemoryLimit)
	}
	// The analysis vmhost's front end and lowering read too, so the page
	// analyzes the stdlib once.
	std.Shared()
	js.Global().Set("nomiRun", js.FuncOf(run))
	js.Global().Set("nomiRunStdlibTest", js.FuncOf(runStdlibTestBody))
	js.Global().Set("nomiTool", js.FuncOf(tool))
	js.Global().Set("nomiFormat", js.FuncOf(formatSrc))
	js.Global().Set("nomiFormatTestBody", js.FuncOf(formatTestBody))
	js.Global().Set("nomiSemTokens", js.FuncOf(semTokensSrc))
	js.Global().Set("nomiHover", js.FuncOf(hoverSrc))
	js.Global().Set("nomiHoverIn", js.FuncOf(hoverInSrc))
	js.Global().Set("nomiSemTokensIn", js.FuncOf(semTokensInSrc))
	js.Global().Set("nomiCompleteIn", js.FuncOf(completeInSrc))
	js.Global().Set("nomiWarm", js.FuncOf(warm))
	js.Global().Set("nomiBuildPicture", js.FuncOf(buildPicture))
	js.Global().Set("nomiPictureEnd", js.FuncOf(pictureEnd))
	// Keep the Go runtime alive so the exported functions stay callable.
	select {}
}
