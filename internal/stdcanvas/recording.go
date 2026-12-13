package stdcanvas

import (
	"strings"
	"sync"
)

// Recording is a display for tests (package doc, "Recording"). Its zero
// value has an empty script: its first NextInput reports closed.
type Recording struct {
	mu     sync.Mutex
	script []Input
	frames []Frame
	// tick is how many inputs the recording has handed out. sounds is what
	// the program said sounds last, and started every sound it started, in
	// order, with the tick it started at.
	tick    int
	sounds  sounds
	started []Started
	// played is the sound the program handed over alone last (Play), or
	// nil.
	played *Played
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
	r.tick++
	return in, true
}

// Sounding keeps playing in place of what it kept before, and keeps each
// sound that starts, by the rule the Browser starts a sound by
// (sounds.say), with the tick the recording is at.
func (r *Recording) Sounding(playing []Playing) {
	r.mu.Lock()
	defer r.mu.Unlock()
	for _, s := range r.sounds.say(playing) {
		r.started = append(r.started, Started{Tick: r.tick, Playing: s.Playing})
	}
}

// Play keeps sound in place of one kept before.
func (r *Recording) Play(sound Played) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.played = &sound
}

// Played is the sound the program handed over alone last, and false when
// it handed over none.
func (r *Recording) Played() (Played, bool) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.played == nil {
		return Played{}, false
	}
	return *r.played, true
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
	if r.sounds.now == nil {
		return nil
	}
	playing := make([]Playing, len(r.sounds.now))
	for i, s := range r.sounds.now {
		playing[i] = s.Playing
	}
	return playing
}

// Started is every sound the program started, first to last, each with
// the tick the recording was at when the program first said it sounds.
func (r *Recording) Started() []Started {
	r.mu.Lock()
	defer r.mu.Unlock()
	return append([]Started(nil), r.started...)
}

// SoundsText is the recording's started sounds one per line, each as
// Started.Text writes it, or "" when the program started none.
func (r *Recording) SoundsText() string {
	var b strings.Builder
	for _, s := range r.Started() {
		b.WriteString(s.Text())
		b.WriteString("\n")
	}
	return b.String()
}
