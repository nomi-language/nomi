package stdcanvas

import "sync"

// Watch is a display over another that keeps the two frames of a run a
// goal lesson compares (package doc, "Comparing frames"): the first frame
// the program presents, and its frame at a later tick, the one on the
// screen when the program asks for the input after that tick. A program
// that never asks that many times, one that shows one picture and returns
// or whose screen closes sooner, has no later frame. What the program
// sounds goes to the display under it as it is.
type Watch struct {
	Display
	tick int

	mu                  sync.Mutex
	asked               int
	first, shown, later *Frame
}

// NewWatch is a Watch over d whose later frame is the one shown at tick.
func NewWatch(d Display, tick int) *Watch {
	return &Watch{Display: d, tick: tick}
}

// Present keeps frame and hands it to the display under the watch.
func (w *Watch) Present(frame Frame) {
	w.mu.Lock()
	if w.first == nil {
		w.first = &frame
	}
	w.shown = &frame
	w.mu.Unlock()
	w.Display.Present(frame)
}

// NextInput keeps the frame on the screen when the program asks for the
// input after the watch's tick, then asks the display under it.
func (w *Watch) NextInput() (Input, bool) {
	w.mu.Lock()
	w.asked++
	if w.asked == w.tick+1 {
		w.later = w.shown
	}
	w.mu.Unlock()
	return w.Display.NextInput()
}

// Restart forgets what the watch has seen, for a program that runs again
// from its start on the same display, as a seek back makes it (Browser.Ended).
// The run watched is then the one that starts again, which, given the
// input the display recorded, shows the same frames at the same ticks.
func (w *Watch) Restart() {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.asked = 0
	w.first, w.shown, w.later = nil, nil, nil
}

// Seen is what a goal lesson compares of a run: its first frame, the empty
// frame when it presented none, and its frame at the later tick, nil when
// it showed none (Watch).
type Seen struct {
	First Frame
	Later *Frame
}

// Seen answers what the watch has seen so far, and whether the program has
// presented a frame.
func (w *Watch) Seen() (seen Seen, drew bool) {
	w.mu.Lock()
	defer w.mu.Unlock()
	if w.first != nil {
		seen.First = *w.first
	}
	if w.later != nil {
		later := *w.later
		seen.Later = &later
	}
	return seen, w.first != nil
}
