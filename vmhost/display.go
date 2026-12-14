package vmhost

import (
	"slices"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/stdcanvas"
)

// Display is a screen a program draws on through std::canvas: Present
// shows a frame, Sounding is told what sounds now, and NextInput waits for
// the next tick and answers the input then, or false once the screen has
// closed. Play is handed the one sound std::sound's `play` hands over.
type Display = stdcanvas.Display

// DisplayFrame is what one `canvas.show` hands a Display, its stage and
// its picture's steps, and DisplayStep one step: std::picture's `Step`.
type (
	DisplayFrame = stdcanvas.Frame
	DisplayStep  = stdcanvas.Step
	DisplayOp    = stdcanvas.Op
)

// DisplayPlaying is a sound one `canvas.sounding` hands a Display, the tick
// it began at and its voices, DisplayPlayed the sound `sound.play` hands
// it, its length in seconds and its voices, DisplayVoice one voice, its
// times in seconds, and DisplayGain one point of a voice's loudness curve.
type (
	DisplayPlaying = stdcanvas.Playing
	DisplayPlayed  = stdcanvas.Played
	DisplayVoice   = stdcanvas.Voice
	DisplayGain    = stdcanvas.Gain
)

// DisplayInput is std::canvas's `Input`: the keys held and pressed, the
// pointer and the controllers at one tick, and DisplayController one
// controller, its buttons by their places in the browser's standard
// mapping.
type (
	DisplayInput      = stdcanvas.Input
	DisplayController = stdcanvas.Controller
)

// RecordingDisplay is a Display for tests: it answers a script of inputs,
// one per tick, then reports closed, and keeps every frame presented, what
// the program said sounds last and the sound it handed over alone last.
type RecordingDisplay = stdcanvas.Recording

// NewRecordingDisplay is a RecordingDisplay over script.
func NewRecordingDisplay(script ...DisplayInput) *RecordingDisplay {
	return stdcanvas.NewRecording(script...)
}

// WithDisplay makes d the screen the program's std::canvas calls draw on,
// for every run of the program. Without one, `canvas.show` and
// `canvas.next_input` stop the program.
func WithDisplay(d Display) Option {
	return func(c *config) { c.display = d }
}

// Presents answers what the program's main hands its screen, from the
// crossings of the display class it reaches (ClassUses): draws, when it
// reaches one of std::canvas's, which show a frame, say what sounds at a
// tick or wait for a tick's input, and sound, when it reaches std::sound's
// `play`, which hands the screen one sound alone. A program that reaches
// neither answers false twice.
func (p *Program) Presents() (draws, sound bool) {
	for _, u := range p.ClassUses(false) {
		switch {
		case u.Class != ClassDisplay:
		case u.Crossing == stdcanvas.PlayCrossing:
			sound = true
		default:
			draws = true
		}
	}
	return draws, sound
}

// ReadsInput reports whether the program reads the input its screen gives
// it: whether a file of the program outside std (its own, and those of
// the packages it depends on) reads a field of a std::canvas `Input`, in
// a field access, a field accessor or a struct pattern that binds one, or
// calls `canvas.next_input`. It answers from what the checker recorded for
// each file: the types of expressions and patterns, and the function each
// call reaches. So a program that calls `canvas.run` and never looks at
// the `Input` its update is given answers false, and so does one that
// calls `canvas.animate`, which std builds on `run`. A program relinked
// from a record has no check at hand, and answers false.
func (p *Program) ReadsInput() bool {
	for i := range p.prog.Modules {
		mod := &p.prog.Modules[i]
		if mod.FA == nil || analysis.IsStdlibKey(mod.FA.Origin) {
			continue
		}
		for _, top := range mod.Nodes {
			reads := false
			analysis.WalkNodes(top, func(n ast.Node) {
				reads = reads || readsCanvasInput(mod.FA, n)
			})
			if reads {
				return true
			}
		}
	}
	return false
}

// readsCanvasInput reports whether n, a node of the file fa checked, reads
// a field of a std::canvas `Input` or calls `canvas.next_input`.
func readsCanvasInput(fa *analysis.FileAnalysis, n ast.Node) bool {
	switch n := n.(type) {
	case *ast.FieldAccess:
		input, ok := canvasInput(fa.ExprTypes[n.Object])
		return ok && n.Field != nil && slices.ContainsFunc(input.Fields, func(f analysis.FieldDef) bool { return f.Name == n.Field.Name })
	case *ast.FieldAccessor:
		_, ok := canvasInput(fa.FieldAccessors[n])
		return ok
	case *ast.StructPattern:
		_, ok := canvasInput(fa.PatternTypes[n])
		return ok && slices.ContainsFunc(n.Fields, func(f ast.StructPatternField) bool {
			_, discarded := f.Pattern.(*ast.WildcardPattern)
			return !discarded
		})
	case *ast.Call:
		call := fa.Calls[n]
		return call != nil && call.Callee.Std == analysis.StdFunc{Module: "std/canvas", Name: "next_input"}
	}
	return false
}

// canvasInput is t as std::canvas's `Input`, or false for another type.
func canvasInput(t analysis.Type) (*analysis.StructType, bool) {
	s, ok := t.(*analysis.StructType)
	return s, ok && s.Origin == "std/canvas" && s.Name == "Input"
}
