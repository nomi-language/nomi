// Package doctest extracts fenced code blocks from Markdown and hidden
// language-tour output expectations.
package doctest

import (
	"errors"
	"fmt"
	"path"
	"slices"
	"strings"
)

// Block is a fenced code block whose info string's first word matched the
// requested language.
type Block struct {
	Lang     string   // the language token, e.g. "nomi"
	Info     []string // remaining info-string words, e.g. ["error"]
	Code     string   // the block body, newline-joined, no trailing newline
	Line     int      // 1-based source line of the opening fence
	Expected []string // optional hidden `<!-- expect ... -->` output lines
	EditHere []Marker // the EditHere markers after the block, before the next fence
}

// EditHere is a line of a tour page that marks a step of a chapter: the
// page shows the program's tabs there, each of which brings the editor of the
// nearest ```nomi-run InfoBuild block above it to that place.
const EditHere = "<!-- edit here -->"

// StepLang is the language of the fence that may follow an EditHere line,
// with only blank lines between: the build block's program as it is after
// the step, one file or the build block's files in the `// FILE:` form,
// with no expect block. While the editor is at the marker's place the
// page offers "Reset to this step", which replaces the reader's program with this one.
const StepLang = "nomi-step"

// Marker is one EditHere line: its 1-based line, and the StepLang fence
// that follows it, or nil.
type Marker struct {
	Line int
	Step *Block
}

// The words a tour ```nomi-run fence may carry after its language.
const (
	// InfoError marks a block that fails on purpose, to compile or while it
	// runs. Its hidden `<!-- expect ... -->` block holds what the tour's
	// runner shows, the diagnostic or the output then the failure (Shown),
	// and the tour marks the block as an expected error.
	InfoError = "error"
	// InfoNoRun marks a block that must compile but whose output differs
	// from run to run (it reads the clock), so a doctest checks it and does
	// not run it.
	InfoNoRun = "no-run"
	// InfoCompileOnly marks a block that must compile but cannot run where
	// the tour runs it: it listens on a port, or does something else a
	// browser cannot. A doctest checks that it compiles and never runs it,
	// and the page shows it as highlighted code with no editor or output.
	InfoCompileOnly = "compile-only"
	// InfoManual marks a block whose run is expensive (a tool runs before
	// it, or it computes a lot), so the tour runs it only when the reader
	// presses its Run button: on page load its output panel shows the
	// block's expect block, which it must have. A doctest runs it like any
	// other block, and it combines with InfoError.
	InfoManual = "manual"
	// InfoLesson marks a First Steps task: one file the reader finishes.
	// The tour runs it only on its Check button (a goal lesson's on its
	// picture's Run, which compares), and shows the ```nomi-hint fences
	// that follow it (none, one or several, one at a time) and then its
	// ```nomi-solution fence on request; the solution is the same file,
	// solved. A lesson whose file holds `test` blocks is
	// checked by them: a doctest requires the starter to fail a test, the
	// solution to pass them all, and the two to differ in their code or in
	// their tests, not both. A goal
	// lesson, with no `test` block, draws: its Run compares the first frame
	// the reader's program draws with the solution's, the goal, which the
	// expect block after the solution's fence holds as a frame section, and
	// when the goal moves, the reader's frame at a later tick with the
	// solution's, which the section holds after FrameHeading's frame. A
	// doctest requires the starter and the solution to draw different
	// first frames or different later ones. A lesson has no
	// `<!-- expect ... -->` block of its own unless
	// its starter draws: the page shows nothing until a run.
	InfoLesson = "lesson"
	// InfoPredict marks a block whose output the reader predicts: the page
	// shows its code and, in place of its output or picture, asks what it
	// will do, and reveals the recorded output or picture when the reader
	// presses Show me. Its editor takes edits after that. A doctest runs it
	// like any other block, and it must have an expect block to reveal. It
	// combines with a block that draws, and with none of InfoLesson,
	// InfoError, InfoNoRun, InfoCompileOnly and InfoManual.
	InfoPredict = "predict"
	// InfoBuild marks the program a chapter's steps change: an editable
	// block like any other, whose editor, with its picture and output, the
	// reader brings to each step. Each EditHere line after it, before the
	// next build block, is a step's place, and the page shows an "Open
	// here" button there and, while the editor is away, at the block's own
	// place, and a StepLang fence after a marker is the block's program
	// after that step. A doctest runs it as any other block, fails a page
	// with a marker no build block comes before, a build block with no
	// marker and a StepLang fence after no build block's marker, and
	// refuses it with InfoLesson, InfoPredict, InfoCompileOnly and
	// InfoError, whose pages show the block another way.
	InfoBuild = "build"
	// InfoFrame marks a block whose frame, the lines every program has,
	// the page draws muted: each line of an import declaration, the line
	// that opens `fn main` and the line of the `end` that closes it (the
	// lines highlight.FrameLines answers), so the eye goes to the lines
	// inside main. It changes nothing a doctest runs, and combines with
	// every other word. A block with it declares a `fn main`.
	InfoFrame = "frame"
	// InfoReadOnly, followed by a glob (`read-only:photos/*`), marks the
	// data files the glob matches as files whose contents the program never
	// reads: only their names matter to the example, so the tour shows them
	// read-only. The glob is path.Match's, over each file's path as its
	// `// FILE:` line writes it; the word may repeat.
	InfoReadOnly = "read-only:"
	// InfoTool, followed by a module and a tool's name
	// (`tool:sqlkit/generate`), marks a block whose every run first runs
	// `nomi tool <module> <name>` in the block's project, as a reader on
	// their machine would before `nomi run`: the files the tool writes
	// replace the block's, in its editor too, and what it prints comes
	// before the run's output (vmhost.ToolMarked). The module is one the
	// tour links (tourpackages.Packages); the word may repeat, and the tools run
	// in order.
	InfoTool = "tool:"
)

// Tool is one InfoTool word's tool: `nomi tool <Module> <Name>`.
type Tool struct {
	Module, Name string
}

// infoWords are the words a ```nomi-run fence may carry.
var infoWords = []string{InfoError, InfoNoRun, InfoCompileOnly, InfoManual, InfoLesson, InfoPredict, InfoBuild, InfoFrame}

// InfoWords answers the words a ```nomi-run fence may carry after its
// language, for a message naming them.
func InfoWords() []string {
	return append(append([]string(nil), infoWords...), InfoReadOnly+"<glob>", InfoTool+"<package>/<name>")
}

// HasInfo reports whether word appears in the block's info string after the
// language token (e.g. "error").
func (b Block) HasInfo(word string) bool {
	for _, w := range b.Info {
		if w == word {
			return true
		}
	}
	return false
}

// Runs reports whether a doctest runs the block and compares its run's
// output: it carries none of InfoError, InfoNoRun and InfoCompileOnly.
func (b Block) Runs() bool {
	return !b.HasInfo(InfoError) && !b.HasInfo(InfoNoRun) && !b.HasInfo(InfoCompileOnly)
}

// CompilesOnly reports whether a doctest only compiles the block: it
// carries InfoNoRun or InfoCompileOnly.
func (b Block) CompilesOnly() bool {
	return b.HasInfo(InfoNoRun) || b.HasInfo(InfoCompileOnly)
}

// UnknownInfo answers the block's info words that are not InfoWords, so a
// misspelled word fails a doctest instead of being dropped.
func (b Block) UnknownInfo() []string {
	var unknown []string
	for _, w := range b.Info {
		glob, marked := strings.CutPrefix(w, InfoReadOnly)
		known := marked && glob != ""
		if tool, ok := strings.CutPrefix(w, InfoTool); ok {
			module, name, cut := strings.Cut(tool, "/")
			known = cut && module != "" && name != ""
		}
		for _, k := range infoWords {
			known = known || w == k
		}
		if !known {
			unknown = append(unknown, w)
		}
	}
	return unknown
}

// ReadOnlyGlobs answers the globs of the block's InfoReadOnly words, in
// order.
func (b Block) ReadOnlyGlobs() []string {
	var globs []string
	for _, w := range b.Info {
		if glob, ok := strings.CutPrefix(w, InfoReadOnly); ok && glob != "" {
			globs = append(globs, glob)
		}
	}
	return globs
}

// Tools answers the tools of the block's InfoTool words, in order.
func (b Block) Tools() []Tool {
	var tools []Tool
	for _, w := range b.Info {
		if tool, ok := strings.CutPrefix(w, InfoTool); ok {
			if module, name, cut := strings.Cut(tool, "/"); cut && module != "" && name != "" {
				tools = append(tools, Tool{Module: module, Name: name})
			}
		}
	}
	return tools
}

// MarkedReadOnly reports whether one of the block's InfoReadOnly globs
// matches name, a file's path as its `// FILE:` line writes it.
func (b Block) MarkedReadOnly(name string) bool {
	for _, glob := range b.ReadOnlyGlobs() {
		if ok, _ := path.Match(glob, name); ok {
			return true
		}
	}
	return false
}

// ExtractBlocks returns every fenced ``` code block in markdown whose info
// string starts with lang. Non-matching fences (other languages, plain fences)
// are skipped.
func ExtractBlocks(markdown, lang string) []Block {
	var blocks []Block
	for _, b := range Fences(markdown) {
		if b.Lang == lang {
			blocks = append(blocks, b)
		}
	}
	return blocks
}

// Fences returns every fenced ``` code block in markdown, in order. A fence
// with no info string has an empty Lang.
func Fences(markdown string) []Block {
	blocks, _ := MarkedFences(markdown)
	return blocks
}

// MarkedFences is Fences, each block with the EditHere markers that follow
// it, each marker with its StepLang fence, and before, the lines of the
// markers that come before the first fence and so follow no block.
func MarkedFences(markdown string) (blocks []Block, before []int) {
	lines := strings.Split(markdown, "\n")
	// marked is the marker the lines since it leave a StepLang fence
	// following, or nil.
	var marked *Marker
	for i := 0; i < len(lines); i++ {
		trimmed := strings.TrimSpace(lines[i])
		if trimmed == EditHere {
			marked = nil
			if len(blocks) == 0 {
				before = append(before, i+1)
			} else {
				last := &blocks[len(blocks)-1]
				last.EditHere = append(last.EditHere, Marker{Line: i + 1})
				marked = &last.EditHere[len(last.EditHere)-1]
			}
			continue
		}
		if trimmed == "" {
			continue
		}
		step := marked
		marked = nil
		if !strings.HasPrefix(trimmed, "```") {
			continue
		}
		info := strings.Fields(strings.TrimPrefix(trimmed, "```"))
		open := i
		i++
		var body []string
		for i < len(lines) && strings.TrimSpace(lines[i]) != "```" {
			body = append(body, lines[i])
			i++
		}
		// i now sits on the closing fence (or at EOF); the outer loop's i++
		// steps past it.
		b := Block{Code: strings.Join(body, "\n"), Line: open + 1}
		if len(info) > 0 {
			b.Lang, b.Info = info[0], info[1:]
		}
		b.Expected, _ = parseHiddenExpect(lines, i+1)
		if step != nil && b.Lang == StepLang {
			step.Step = &b
		}
		blocks = append(blocks, b)
	}
	return blocks, before
}

// DocCommentMarkdown answers the Markdown a Nomi file's `///` and `//#`
// doc comments hold, which the stdlib reference renders: each such line's
// text after its marker and one space, and every other line empty, so a
// line of the answer is the same line of src.
func DocCommentMarkdown(src string) string {
	lines := strings.Split(src, "\n")
	for i, l := range lines {
		trimmed := strings.TrimLeft(l, " \t")
		text, ok := strings.CutPrefix(trimmed, "///")
		if !ok {
			text, ok = strings.CutPrefix(trimmed, "//#")
		}
		if ok {
			lines[i] = strings.TrimPrefix(text, " ")
		} else {
			lines[i] = ""
		}
	}
	return strings.Join(lines, "\n")
}

func parseHiddenExpect(lines []string, start int) ([]string, bool) {
	if start >= len(lines) {
		return nil, false
	}
	if strings.TrimSpace(lines[start]) != "<!-- expect" {
		return nil, false
	}
	var expected []string
	for i := start + 1; i < len(lines); i++ {
		if strings.TrimSpace(lines[i]) == "-->" {
			return expected, true
		}
		expected = append(expected, lines[i])
	}
	return expected, true
}

// Shown is a run's output panel as the tour's runner shows it
// (tour-client.mjs's showOutput): what the program printed, then, on the
// line after it, the failure that stopped it: a `todo` reached, a trap, or
// the `error: ` line of an `Err` from main. A block that stops on purpose
// holds this text in its expect block, so its failure is part of what a
// doctest compares.
func Shown(output, failure string) string {
	if failure == "" {
		return output
	}
	if output != "" && !strings.HasSuffix(output, "\n") {
		output += "\n"
	}
	return output + failure
}

// FrameHeading opens the frame section of a block that draws: its expect
// block holds what the page shows in the output panel, then this line, then
// the first frame the program presented: its stage, then one step per line
// (stdcanvas.Frame.Text). The page shapes the block's picture to that
// stage and draws that frame as the picture before any run, and its build
// knows a block that draws by the section (rehype-shiki.mjs's
// FRAME_HEADING, the same line). The section is the last line that reads
// FrameHeading and the lines after it.
//
// A program still running at a later tick, an animation, holds a second
// frame in the section, after a line that reads LaterFrameHeading
// (rehype-shiki.mjs's LATER_FRAME_HEADING): the frame it showed at that
// tick (stdcanvas.Watch). The page gives an animation's picture a time
// control, and for a goal lesson's goal the reader's frame at that tick
// must match it too.
//
// A program that starts a sound holds, after its last frame, a line that
// reads SoundsHeading (rehype-shiki.mjs's SOUNDS_HEADING) and then each
// sound it started, in order, one per line: the tick it started at and
// the sound (stdcanvas.Started.Text). A program that starts none has no
// such line. The page draws nothing from them; they hold a run's sounds
// to its record.
//
// A program that reads its input (vmhost's Program.ReadsInput) ends the
// section with a line that reads InputHeading (rehype-shiki.mjs's
// INPUT_HEADING), after its last frame and its sounds. The page gives
// such a picture its time control's button alone and no coordinate grid,
// from before any run.
const (
	FrameHeading      = "first frame:"
	LaterFrameHeading = "later frame:"
	SoundsHeading     = "sounds:"
	InputHeading      = "reads input"
)

// WithFrame is shown, what the output panel shows, followed by the frame
// section holding first, a frame's text, later, the later frame's text, or
// "" for none, and sounds, the started sounds' lines, or "" for none, and
// ending in InputHeading's line when readsInput.
func WithFrame(shown, first, later, sounds string, readsInput bool) string {
	if shown != "" && !strings.HasSuffix(shown, "\n") {
		shown += "\n"
	}
	section := shown + FrameHeading + "\n" + first
	if later != "" {
		section = lineEnded(section) + LaterFrameHeading + "\n" + later
	}
	if sounds != "" {
		section = lineEnded(section) + SoundsHeading + "\n" + sounds
	}
	if readsInput {
		section = lineEnded(section) + InputHeading + "\n"
	}
	return section
}

// lineEnded is text ending in a line break.
func lineEnded(text string) string {
	if strings.HasSuffix(text, "\n") {
		return text
	}
	return text + "\n"
}

// SoundHeading opens the sound section of a block whose program hands its
// screen one sound alone (std::sound's `play`) and draws nothing: its
// expect block holds what the page shows in the output panel, then this
// line, then the sound the program handed over last, a line each
// (stdcanvas.Played.Text): its length, `seconds: 0.2`, and then each voice
// as Nomi writes std/canvas/host's `Voice` value. Such a block has no frame
// section.
const SoundHeading = "sound:"

// WithSound is shown, what the output panel shows, followed by the sound
// section holding sound, a played sound's lines (stdcanvas.Played.Text).
func WithSound(shown, sound string) string {
	if shown != "" && !strings.HasSuffix(shown, "\n") {
		shown += "\n"
	}
	return shown + SoundHeading + "\n" + sound
}

// SplitFrame answers an expect block's lines before its frame section, the
// section's first frame, its later frame (nil for none) and its started
// sounds' lines (nil for none), whether it has a section, and whether the
// section ends in InputHeading's line (WithFrame). No frame holds the
// sounds or that line.
func SplitFrame(expected []string) (shown, first, later, sounds []string, draws, readsInput bool) {
	for i := len(expected) - 1; i >= 0; i-- {
		if expected[i] == FrameHeading {
			first = expected[i+1:]
			if n := len(first); n > 0 && first[n-1] == InputHeading {
				first, readsInput = first[:n-1], true
			}
			if j := slices.Index(first, SoundsHeading); j >= 0 {
				first, sounds = first[:j], first[j+1:]
			}
			if j := slices.Index(first, LaterFrameHeading); j >= 0 {
				first, later = first[:j], first[j+1:]
			}
			return expected[:i], first, later, sounds, true, readsInput
		}
	}
	return expected, nil, nil, nil, false, false
}

// CheckOutput compares captured program output against expected lines. It is a
// no-op (nil) when expected is empty. Otherwise it requires an exact
// line-by-line match and returns a descriptive error listing every mismatch.
func CheckOutput(expected []string, output string) error {
	if len(expected) == 0 {
		return nil
	}
	actual := strings.Split(strings.TrimRight(output, "\n"), "\n")
	if len(actual) != len(expected) {
		return fmt.Errorf("expected %d output lines, got %d\nexpected: %v\nactual:   %v",
			len(expected), len(actual), expected, actual)
	}
	var mismatches []string
	for i := range expected {
		if actual[i] != expected[i] {
			mismatches = append(mismatches,
				fmt.Sprintf("line %d: expected %q, got %q", i+1, expected[i], actual[i]))
		}
	}
	if len(mismatches) > 0 {
		return errors.New(strings.Join(mismatches, "\n"))
	}
	return nil
}
