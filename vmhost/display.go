package vmhost

import "github.com/nomi-language/nomi/internal/stdcanvas"

// Display is a screen a program draws on through std::canvas: Present
// shows a frame, and NextInput waits for the next tick and answers the
// input then, or false once the screen has closed.
type Display = stdcanvas.Display

// DisplayFrame is what one `canvas.show` hands a Display, its stage and
// its picture's steps, and DisplayStep one step: std::picture's `Step`.
type (
	DisplayFrame = stdcanvas.Frame
	DisplayStep  = stdcanvas.Step
	DisplayOp    = stdcanvas.Op
)

// DisplayInput is std::canvas's `Input`: the keys held and the pointer at
// one tick.
type DisplayInput = stdcanvas.Input

// RecordingDisplay is a Display for tests: it answers a script of inputs,
// one per tick, then reports closed, and keeps every frame presented.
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
