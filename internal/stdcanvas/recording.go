package stdcanvas

import "sync"

// Recording is a display for tests (package doc, "Recording"). Its zero
// value has an empty script: its first NextInput reports closed.
type Recording struct {
	mu       sync.Mutex
	script   []Input
	frames   []Frame
	sounding []Playing
}

// NewRecording is a display that answers script's inputs, one per tick,
// and then reports closed.
func NewRecording(script ...Input) *Recording {
	return &Recording{script: script}
}

// Present keeps frame.
func (r *Recording) Present(frame Frame) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.frames = append(r.frames, frame)
}

// NextInput hands out the script's next input, or false once it is spent.
func (r *Recording) NextInput() (Input, bool) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if len(r.script) == 0 {
		return Input{}, false
	}
	in := r.script[0]
	r.script = r.script[1:]
	return in, true
}

// Sounding keeps playing in place of what it kept before.
func (r *Recording) Sounding(playing []Playing) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.sounding = playing
}

// Frames is every frame presented, first to last.
func (r *Recording) Frames() []Frame {
	r.mu.Lock()
	defer r.mu.Unlock()
	return append([]Frame(nil), r.frames...)
}

// Sounds is what the program said sounds last, nil when it said nothing.
func (r *Recording) Sounds() []Playing {
	r.mu.Lock()
	defer r.mu.Unlock()
	return r.sounding
}
