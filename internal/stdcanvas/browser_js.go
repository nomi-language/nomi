//go:build js && wasm

package stdcanvas

import (
	"fmt"
	"math"
	"slices"
	"strconv"
	"strings"
	"sync"
	"syscall/js"
	"time"
)

// faces is each Face's font families, by tag: the faces of that kind a
// host may have, then faces that have the emoji, then the kind's generic
// family, so an emoji draws in every face.
var faces = []string{
	FaceSans:      `system-ui, ` + emojiFaces + `, sans-serif`,
	FaceSerif:     `ui-serif, Georgia, ` + emojiFaces + `, serif`,
	FaceMonospace: `ui-monospace, Menlo, Consolas, ` + emojiFaces + `, monospace`,
}

const emojiFaces = `"Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji"`

// textFont is a text step's font, as a context's font property takes it:
// slanted when it is italic, bold when its weight is, its size in units,
// then its face's families.
func textFont(s Step) string {
	font := ""
	if s.Italic {
		font += "italic "
	}
	if s.Weight.Tag == WeightBold {
		font += "bold "
	}
	family := faces[FaceSans]
	if s.Face.Tag != 0 && int(s.Face.Tag) < len(faces) {
		family = faces[s.Face.Tag]
	}
	return font + strconv.FormatFloat(s.Size, 'f', -1, 64) + "px " + family
}

// textAlign is a text step's alignment as a context's textAlign property
// takes it.
func textAlign(a Anchor) string {
	if a.Tag == 0 || int(a.Tag) >= len(anchorNames) {
		return "center"
	}
	return strings.ToLower(anchorNames[a.Tag])
}

// Browser is a display over a JavaScript 2D drawing context (package doc,
// "In a browser"). Its input comes from Key, Pointer, Button, Pads, LetGo
// and Stop, which the page calls with what its reader does, Pause and Resume,
// which it calls when its reader cannot see the canvas or pauses the
// program and when the program may go on, and Seek, which sets the
// program's time (Events), or from another display on its clock that it
// follows (Follow). Its ticks come from its Clock, which other displays may
// share. A page that sounds hears what the program sounds (OnSounds), and
// the sound a program hands over alone (OnPlay).
type Browser struct {
	ctx   js.Value
	clock *Clock
	// onStage hears each new stage a frame names (OnStage), or is nil.
	onStage func(Stage)
	// onShow hears each frame drawn and its tick (OnShow), or is nil.
	onShow func(frame Frame, tick int)
	// onSounds hears what sounds changed, at the frame drawn after the
	// change (OnSounds), or is nil.
	onSounds func(SoundEvent)
	// onPlay hears each sound the program hands over alone (OnPlay), or is
	// nil.
	onPlay func(Played)
	// last is the frame drawn last, which Resize draws again.
	last Frame

	mu sync.Mutex
	// held is each key held and struck each key that went down since the
	// input last read them, as down and pressed are for the button.
	held, struck       map[string]bool
	pointerX, pointerY float64
	down, pressed      bool
	// pads is the controllers the page read last (Pads).
	pads    pads
	stopped bool
	// left is set once the display has left its clock (Stop, Ended).
	left bool
	// wake is closed, and replaced, when a waiting NextInput must look at
	// the display again: at Stop and at Seek.
	wake chan struct{}
	// resumed is closed when a pause ends, and nil while the display is
	// not paused.
	resumed chan struct{}
	// stage is the stage of the frame drawn last, which Pointer measures
	// in.
	stage Stage

	// tick is how many ticks the program has seen since it started: how
	// many inputs NextInput has answered. The frame presented while it is
	// n is the frame of tick n.
	tick int
	// recording is set by Record, and by a follower's Follow. seen is then
	// the input answered at each tick, seen[n] at tick n+1, which a seek
	// replays and a follower answers. A live tick before settled has been
	// decided in this course of the run, by the display or its follower,
	// whichever read it first, and is the record's; a live tick from
	// settled on is decided anew (inputAt).
	recording bool
	seen      []Input
	settled   int
	// lead is the display whose input this one answers (Follow), or nil.
	lead *Browser
	// from is the first tick whose frame is drawn: 0, or the tick a seek
	// asked for. Before it NextInput answers at once from seen, and
	// Present draws nothing (package doc, "Seeking").
	from int
	// undrawn is the frame presented last before from, which is drawn
	// when the program reaches from without presenting another, or ends.
	undrawn *Frame
	// again is set by a seek to a tick before the one the program is at:
	// the program must end and run again from its start (Ended).
	again bool

	// sounds is what the program said sounds last (Sounding), each with
	// the id the page knows it by, and told the ids the page was last told
	// sound. retell is set by a pause, and so by a seek, when the page
	// silences the run: the next event it hears is a reset.
	sounds sounds
	told   []int
	retell bool
}

// NewBrowser is a display drawing on ctx, a CanvasRenderingContext2D or an
// OffscreenCanvasRenderingContext2D, on a clock of its own, which ticks 60
// times a second.
func NewBrowser(ctx js.Value) *Browser { return NewClock().Browser(ctx) }

// newBrowser is a display drawing on ctx on a clock of its own whose ticks
// come from ticks.
func newBrowser(ctx js.Value, ticks <-chan time.Time) *Browser { return newClock(ticks).Browser(ctx) }

// OnStage has f hear the stage of each frame presented whose stage is not
// the one before it, for a page that gives its canvas the stage's shape.
// Before such a frame is drawn the canvas takes the stage's shape at its
// width, so the frame fills it as the page's canvas will show it.
func (b *Browser) OnStage(f func(Stage)) { b.onStage = f }

// OnShow has f hear each frame the display draws and its tick, for a page
// that shows the program's time or compares its frames. A frame a seek's
// replay passes is not drawn, so f hears only the frames the reader sees.
func (b *Browser) OnShow(f func(frame Frame, tick int)) { b.onShow = f }

// OnSounds has f hear what the program sounds, for a page that plays it
// (package doc, "In a browser"). At the first frame drawn after the
// program says it sounds something else, f hears the sounds that stopped
// and the sounds that started. While the program is paused, and while a
// seek replays its ticks, f hears nothing; at the first frame drawn after
// it goes on, f hears a reset that starts every sound sounding then.
func (b *Browser) OnSounds(f func(SoundEvent)) { b.onSounds = f }

// OnPlay has f hear each sound the program hands the display alone
// (std::sound's `play`), for a page that plays it, as the program hands it
// over. A second replaces the first.
func (b *Browser) OnPlay(f func(Played)) { b.onPlay = f }

// Record has the display keep the input it answers at each tick, which a
// seek replays (Seek). A page that seeks asks for it. One that does not
// keeps no record, so a long run's memory does not grow with its ticks.
func (b *Browser) Record() {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.recording = true
}

// Follow has the display answer, at each tick, the input lead answers at
// that tick, live and in a seek's replay, and never its own keys or
// pointer (package doc, "Pictures in step"). lead is another display on
// the same clock, which keeps its record (Record) for this display to
// read. Once lead has left the clock the display answers nothing held.
func (b *Browser) Follow(lead *Browser) {
	if lead == b || lead.clock != b.clock {
		panic("stdcanvas: a display follows another display on its clock")
	}
	lead.Record()
	b.mu.Lock()
	defer b.mu.Unlock()
	b.lead = lead
}

// Key reports the key code (a KeyboardEvent.code) going down or up. A key
// going down that is not held is a press the next input reports, as
// Button's is; a key that is held already, as the browser's auto-repeat
// reports it again and again, presses nothing. A key with no code is
// ignored, and so is every key while the display is paused.
func (b *Browser) Key(code string, down bool) {
	if code == "" {
		return
	}
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.resumed != nil {
		return
	}
	if down {
		if !b.held[code] {
			b.struck[code] = true
		}
		b.held[code] = true
	} else {
		delete(b.held, code)
	}
}

// Pointer reports the pointer at x, y in the canvas's pixels, from its top
// left corner, which the next input gives in the units of the stage
// presented last, unrounded.
func (b *Browser) Pointer(x, y float64) {
	w, h := b.size()
	b.mu.Lock()
	defer b.mu.Unlock()
	scale, cx, cy := fit(w, h, b.stage)
	if scale <= 0 {
		return
	}
	b.pointerX = (x - cx) / scale
	b.pointerY = (cy - y) / scale
}

// Button reports the pointer's main button, or a touch, going down or up.
// Going down is a press the next input reports. While the display is
// paused it is ignored.
func (b *Browser) Button(down bool) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.resumed != nil {
		return
	}
	b.down = down
	if down {
		b.pressed = true
	}
}

// Pads reports the controllers the page reads at one moment, each as the
// browser reports it, in place of those it read before (package doc,
// "Controllers"). A button that went down since the page last read its
// controller is a press the next input reports, as a key's is, but while
// the display is paused, when it is held and presses nothing.
func (b *Browser) Pads(read []Pad) {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.pads.report(read, b.resumed != nil)
}

// LetGo lets go of every key and the button, as when the canvas loses
// the keys and no key-up or button-up will reach it.
func (b *Browser) LetGo() {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.letGo()
}

// letGo is LetGo with b.mu held.
func (b *Browser) letGo() {
	clear(b.held)
	b.down = false
}

// Pause holds the program at its next NextInput, or the one it is waiting
// in, until Resume or Stop, as while the page cannot see the canvas. It
// lets go of every key and the button, as LetGo does, and its clock gives
// no tick until Resume, to this display or any other on it.
func (b *Browser) Pause() {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.pause()
}

// pause is Pause with b.mu held.
func (b *Browser) pause() {
	if b.stopped || b.resumed != nil {
		return
	}
	b.resumed = make(chan struct{})
	b.retell = true
	b.letGo()
	b.clock.hold()
}

// Resume lets a paused program go on: its NextInput answers at the first
// tick after this call, and the program carries on from where it was.
func (b *Browser) Resume() {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.resumed == nil {
		return
	}
	close(b.resumed)
	b.resumed = nil
	if !b.stopped {
		b.clock.unhold()
	}
}

// Stop closes the display: NextInput answers false from now on, and a
// call waiting for a tick or held by a pause returns. The display leaves
// its clock.
func (b *Browser) Stop() {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.stopped {
		return
	}
	b.stopped = true
	if b.resumed != nil {
		b.clock.unhold()
	}
	b.leave()
	b.wakeUp()
}

// leave takes the display off its clock, once. b.mu is held.
func (b *Browser) leave() {
	if !b.left {
		b.left = true
		b.clock.leave()
	}
}

// wakeUp has a waiting NextInput look at the display again. b.mu is held.
func (b *Browser) wakeUp() {
	close(b.wake)
	b.wake = make(chan struct{})
}

// Seek sets the program's time to tick (package doc, "Seeking"). It
// pauses the display, as Pause does, and the program passes the ticks up
// to tick at once, each answered with the input this run answered at it
// (Record), or nothing held past the record, and presenting frames that
// are not drawn. It is held at the input after tick, with the frame of
// tick drawn, until Resume. A program cannot run backward, so for a tick
// before the one it is at, its next NextInput answers closed, its main
// returns, and its runner runs it again from its start (Ended). For a
// later tick it goes on from where it is.
func (b *Browser) Seek(tick int) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.stopped {
		return
	}
	b.from = max(tick, 0)
	// The ticks from the one sought on are another course of the run.
	b.settled = min(b.settled, b.from)
	if b.from < b.tick {
		b.again = true
	}
	b.pause()
	b.wakeUp()
}

// Ended is told that the program's main returned, and answers whether to
// run it again from its start, for a seek to a tick before the one it was
// at. The display then counts its ticks from 0 again, and keeps the pause
// the seek began. A run that ends for good leaves the clock, so the
// displays it shares go on without it, and, past frames a seek's replay
// did not draw, draws the last of them.
func (b *Browser) Ended() (again bool) {
	b.mu.Lock()
	again = b.again && !b.stopped
	b.again = false
	undrawn, tick := b.undrawn, b.tick
	b.undrawn = nil
	if again {
		b.tick = 0
		// The run that starts again sounds nothing until it says so.
		b.sounds.now = nil
	} else {
		b.leave()
	}
	b.mu.Unlock()
	if !again && undrawn != nil {
		b.show(*undrawn, tick)
	}
	return again
}

// Resize makes the canvas w by h pixels, which clears it, and draws the
// frame presented last again.
func (b *Browser) Resize(w, h int) {
	if w <= 0 || h <= 0 {
		return
	}
	canvas := b.ctx.Get("canvas")
	canvas.Set("width", w)
	canvas.Set("height", h)
	if b.last.Stage != (Stage{}) {
		b.draw(b.last)
	}
}

// Events is the functions a page calls with what its reader does, by
// name, as js.ValueOf takes them: key(code, down), pointer(x, y),
// button(down), pads(list), letGo(), resize(width, height), pause(),
// resume(), seek(tick) and stop(). pads takes a list of controllers, each
// { index, mapping, axes, values, pressed } (padsOf).
func (b *Browser) Events() map[string]any {
	arg := func(args []js.Value, i int) js.Value {
		if i < len(args) {
			return args[i]
		}
		return js.Undefined()
	}
	number := func(v js.Value) float64 {
		if v.Type() != js.TypeNumber {
			return 0
		}
		return v.Float()
	}
	return map[string]any{
		"key": js.FuncOf(func(_ js.Value, args []js.Value) any {
			if code := arg(args, 0); code.Type() == js.TypeString {
				b.Key(code.String(), arg(args, 1).Truthy())
			}
			return nil
		}),
		"pointer": js.FuncOf(func(_ js.Value, args []js.Value) any {
			b.Pointer(number(arg(args, 0)), number(arg(args, 1)))
			return nil
		}),
		"button": js.FuncOf(func(_ js.Value, args []js.Value) any {
			b.Button(arg(args, 0).Truthy())
			return nil
		}),
		"pads": js.FuncOf(func(_ js.Value, args []js.Value) any {
			b.Pads(padsOf(arg(args, 0)))
			return nil
		}),
		"letGo": js.FuncOf(func(js.Value, []js.Value) any {
			b.LetGo()
			return nil
		}),
		"resize": js.FuncOf(func(_ js.Value, args []js.Value) any {
			b.Resize(int(number(arg(args, 0))), int(number(arg(args, 1))))
			return nil
		}),
		"pause": js.FuncOf(func(js.Value, []js.Value) any {
			b.Pause()
			return nil
		}),
		"resume": js.FuncOf(func(js.Value, []js.Value) any {
			b.Resume()
			return nil
		}),
		"seek": js.FuncOf(func(_ js.Value, args []js.Value) any {
			b.Seek(int(number(arg(args, 0))))
			return nil
		}),
		"stop": js.FuncOf(func(js.Value, []js.Value) any {
			b.Stop()
			return nil
		}),
	}
}

// padsOf reads the controllers a page hands Pads, a list of { index,
// mapping, axes, values, pressed }: a Gamepad's index and mapping, its
// axes, and its buttons' values and whether each is pressed. A part that
// is missing or of another type reads as none.
func padsOf(list js.Value) []Pad {
	length := func(v js.Value) int {
		if v.Type() != js.TypeObject || v.Get("length").Type() != js.TypeNumber {
			return 0
		}
		return v.Get("length").Int()
	}
	number := func(v js.Value) float64 {
		if v.Type() != js.TypeNumber {
			return 0
		}
		return v.Float()
	}
	numbers := func(v js.Value) []float64 {
		out := make([]float64, length(v))
		for i := range out {
			out[i] = number(v.Index(i))
		}
		return out
	}
	read := make([]Pad, 0, length(list))
	for i := range length(list) {
		v := list.Index(i)
		if v.Type() != js.TypeObject || v.Get("index").Type() != js.TypeNumber {
			continue
		}
		pad := Pad{Index: v.Get("index").Int(), Axes: numbers(v.Get("axes")), Values: numbers(v.Get("values")), Pressed: make([]bool, length(v.Get("pressed")))}
		if m := v.Get("mapping"); m.Type() == js.TypeString {
			pad.Mapping = m.String()
		}
		for j := range pad.Pressed {
			pad.Pressed[j] = v.Get("pressed").Index(j).Truthy()
		}
		read = append(read, pad)
	}
	return read
}

// NextInput waits for its clock's next tick and answers the input then
// (Clock). While the display is paused it waits for Resume, and then for a
// tick after it, so the program sees one tick for the whole pause. Before
// the tick a seek asked for it answers at once (Seek). A display that
// follows another answers that one's input at the tick (Follow).
func (b *Browser) NextInput() (Input, bool) {
	for {
		b.mu.Lock()
		if b.stopped || b.again {
			b.mu.Unlock()
			return Input{}, false
		}
		if b.tick < b.from {
			in := b.answer(false)
			b.mu.Unlock()
			return in, true
		}
		undrawn, tick := b.undrawn, b.tick
		b.undrawn = nil
		resumed, wake := b.resumed, b.wake
		b.mu.Unlock()
		if undrawn != nil {
			b.show(*undrawn, tick)
		}
		if resumed != nil {
			select {
			case <-resumed:
			case <-wake:
			}
			continue
		}
		if !b.clock.next(wake) {
			continue
		}
		b.mu.Lock()
		if b.stopped || b.again {
			b.mu.Unlock()
			return Input{}, false
		}
		in := b.answer(true)
		b.mu.Unlock()
		return in, true
	}
}

// answer is the input of the display's next tick, live or one a seek
// passes, and counts the tick: its lead's input at that tick, for a
// display that follows one (Follow), else its own. A lead that has left
// the clock answers nothing held, and so does a lead whose program is to
// run again, for the live tick it will not see, which then stays out of
// its record. b.mu is held.
func (b *Browser) answer(live bool) Input {
	var in Input
	if lead := b.lead; lead != nil {
		lead.mu.Lock()
		if lead.left || live && lead.again {
			in = nothing()
		} else {
			in = lead.inputAt(b.tick, live)
		}
		lead.mu.Unlock()
	} else {
		in = b.inputAt(b.tick, live)
	}
	b.tick++
	return in
}

// inputAt is the display's input at tick n+1, the one place it is
// decided. A tick a seek passes is the record's, or nothing held past it,
// which then extends the record. A live tick this course of the run has
// decided already, for whichever of the display and its follower read it
// first, is the record's. Any other live tick is decided now, as what the
// reader holds, and it replaces the record from there, which was another
// course's. b.mu is held.
func (b *Browser) inputAt(n int, live bool) Input {
	if !live {
		if n < len(b.seen) {
			return b.seen[n]
		}
		if b.recording && n == len(b.seen) {
			b.seen = append(b.seen, nothing())
		}
		return nothing()
	}
	if b.recording && n < b.settled {
		return b.seen[n]
	}
	in := Input{Keys: codes(b.held), KeysPressed: codes(b.struck), PointerX: b.pointerX, PointerY: b.pointerY, PointerDown: b.down, PointerPressed: b.pressed, Controllers: b.pads.read()}
	clear(b.struck)
	b.pressed = false
	if b.recording && n <= len(b.seen) {
		b.seen = append(b.seen[:n], in)
		b.settled = n + 1
	}
	return in
}

// nothing is the input with nothing held or pressed, the pointer at 0, 0
// and no controller.
func nothing() Input {
	return Input{Keys: []string{}, KeysPressed: []string{}, Controllers: []Controller{}}
}

// codes is the key codes set in keys, sorted.
func codes(keys map[string]bool) []string {
	out := make([]string, 0, len(keys))
	for code := range keys {
		out = append(out, code)
	}
	slices.Sort(out)
	return out
}

// size is the canvas's size in pixels.
func (b *Browser) size() (w, h float64) {
	canvas := b.ctx.Get("canvas")
	return canvas.Get("width").Float(), canvas.Get("height").Float()
}

// fit is how stage sits on a canvas w by h pixels: as large as fits with
// its shape kept, scale pixels to a unit, its center at cx, cy. A stage of
// no area has no scale.
func fit(w, h float64, stage Stage) (scale, cx, cy float64) {
	if stage.Width <= 0 || stage.Height <= 0 {
		return 0, w / 2, h / 2
	}
	return math.Min(w/float64(stage.Width), h/float64(stage.Height)), w / 2, h / 2
}

// Present follows the frame's steps on the canvas (show), but for a frame
// a seek passes, before the tick it asked for, which is kept undrawn, and
// a frame of a program that is to run again, which is dropped.
func (b *Browser) Present(frame Frame) {
	b.mu.Lock()
	tick := b.tick
	switch {
	case b.again:
		b.mu.Unlock()
		return
	case tick < b.from:
		b.undrawn = &frame
		b.mu.Unlock()
		return
	}
	b.undrawn = nil
	b.mu.Unlock()
	b.show(frame, tick)
}

// show draws frame, the frame of tick, and tells onShow. A frame on a
// stage other than the one before it first tells onStage, which the
// canvas takes the shape of.
func (b *Browser) show(frame Frame, tick int) {
	b.mu.Lock()
	changed := frame.Stage != b.stage
	b.stage = frame.Stage
	b.mu.Unlock()
	if changed && b.onStage != nil && frame.Stage.Width > 0 && frame.Stage.Height > 0 {
		canvas := b.ctx.Get("canvas")
		w := canvas.Get("width").Float()
		canvas.Set("height", max(1, int(math.Round(w*float64(frame.Stage.Height)/float64(frame.Stage.Width)))))
		b.onStage(frame.Stage)
	}
	b.last = frame
	b.draw(frame)
	b.tell(tick)
	if b.onShow != nil {
		b.onShow(frame, tick)
	}
}

// SoundEvent is what a page that sounds hears at a frame drawn (OnSounds):
// the display's tick, the ids of the sounds that stopped, and the sounds
// that started. Reset says the page silenced the run for a pause or a
// seek, and Start holds every sound sounding now.
type SoundEvent struct {
	Tick  int
	Reset bool
	Stop  []int
	Start []Sound
}

// Value is the event as the page reads it, a plain object for
// js.ValueOf: {tick, reset, stop, start}, each start {id, began, voices},
// its voices as voicesValue writes them.
func (e SoundEvent) Value() map[string]any {
	stop := make([]any, len(e.Stop))
	for i, id := range e.Stop {
		stop[i] = id
	}
	start := make([]any, len(e.Start))
	for i, s := range e.Start {
		start[i] = map[string]any{"id": s.ID, "began": s.Began.Saturated(), "voices": voicesValue(s.Voices)}
	}
	return map[string]any{"tick": e.Tick, "reset": e.Reset, "stop": stop, "start": start}
}

// Sounding takes what the program says sounds now, and keeps each sound's
// id as sounds.say decides it. The page hears the change at the next
// frame drawn (tell). A program that is to run again says nothing.
func (b *Browser) Sounding(playing []Playing) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.stopped || b.again {
		return
	}
	b.sounds.say(playing)
}

// Play tells the page, when it asks (OnPlay), the sound the program hands
// over alone, at once: a program that only makes a sound draws no frame to
// tell it at. A display that has stopped tells nothing.
func (b *Browser) Play(sound Played) {
	b.mu.Lock()
	stopped := b.stopped
	b.mu.Unlock()
	if b.onPlay != nil && !stopped {
		b.onPlay(sound)
	}
}

// tell has the page hear, at the frame of tick, what sounds changed since
// it last heard: the sounds it was told of that no longer sound, and the
// ones that sound that it was not told of. While the display is paused,
// and once it has stopped or left its clock, it hears nothing. After a
// pause, which silenced the run, it hears a reset with every sound
// sounding, or nothing when none does.
func (b *Browser) tell(tick int) {
	if b.onSounds == nil {
		return
	}
	b.mu.Lock()
	if b.stopped || b.left || b.resumed != nil {
		b.mu.Unlock()
		return
	}
	e := SoundEvent{Tick: tick, Reset: b.retell}
	if b.retell {
		b.told, b.retell = nil, false
	}
	ids := make([]int, len(b.sounds.now))
	for i, s := range b.sounds.now {
		ids[i] = s.ID
		if !slices.Contains(b.told, s.ID) {
			e.Start = append(e.Start, s)
		}
	}
	for _, id := range b.told {
		if !slices.Contains(ids, id) {
			e.Stop = append(e.Stop, id)
		}
	}
	b.told = ids
	b.mu.Unlock()
	if len(e.Stop) > 0 || len(e.Start) > 0 {
		b.onSounds(e)
	}
}

// draw clears the canvas, paints the stage white and follows the frame's
// steps on it, in stage units: the origin at the center, y up. Nothing is
// drawn outside the stage. A Restore with no Save before it in the frame
// does nothing, and a Save left open ends with the frame.
func (b *Browser) draw(frame Frame) {
	c := b.ctx
	w, h := b.size()
	scale, cx, cy := fit(w, h, frame.Stage)
	c.Call("save")
	c.Call("setTransform", 1, 0, 0, 1, 0, 0)
	c.Call("clearRect", 0, 0, w, h)
	if scale <= 0 {
		c.Call("restore")
		return
	}
	sw, sh := float64(frame.Stage.Width), float64(frame.Stage.Height)
	c.Call("setTransform", scale, 0, 0, -scale, cx, cy)
	c.Call("beginPath")
	c.Call("rect", -sw/2, -sh/2, sw, sh)
	c.Call("clip")
	c.Set("fillStyle", "rgb(255, 255, 255)")
	c.Call("fillRect", -sw/2, -sh/2, sw, sh)
	depth := 0
	for _, s := range frame.Steps {
		depth = b.step(s, depth)
	}
	for ; depth >= 0; depth-- {
		c.Call("restore")
	}
}

// step follows one step, depth Saves deep, and answers the depth after it.
func (b *Browser) step(s Step, depth int) int {
	c := b.ctx
	switch s.Op {
	case OpSave:
		c.Call("save")
		return depth + 1
	case OpRestore:
		if depth == 0 {
			return 0
		}
		c.Call("restore")
		return depth - 1
	case OpMove:
		c.Call("translate", s.X, s.Y)
	case OpTurn:
		c.Call("rotate", s.Degrees*math.Pi/180)
	case OpScale:
		c.Call("scale", s.Wide, s.Tall)
	case OpOpacity:
		c.Set("globalAlpha", min(max(s.Amount, 0), 1))
	case OpCircle:
		// A context refuses an arc of negative radius.
		if s.Radius > 0 {
			c.Call("beginPath")
			c.Call("arc", 0, 0, s.Radius, 0, 2*math.Pi)
			b.paint(s.Fill, s.Outline)
		}
	case OpRectangle:
		c.Call("beginPath")
		c.Call("rect", -s.Width/2, -s.Height/2, s.Width, s.Height)
		b.paint(s.Fill, s.Outline)
	case OpOval:
		// A context refuses an ellipse of negative radius.
		if s.Width > 0 && s.Height > 0 {
			c.Call("beginPath")
			c.Call("ellipse", 0, 0, s.Width/2, s.Height/2, 0, 0, 2*math.Pi)
			b.paint(s.Fill, s.Outline)
		}
	case OpLine:
		if s.Thickness > 0 {
			c.Call("beginPath")
			c.Call("moveTo", 0, 0)
			c.Call("lineTo", s.X, s.Y)
			b.stroke(Outline{Color: s.Color, Thickness: s.Thickness}, "stroke")
		}
	case OpText:
		// A context's font has no size of zero or less.
		if s.Size <= 0 {
			break
		}
		// Upright: the stage's y grows upward, a glyph's downward.
		c.Call("save")
		c.Call("scale", 1, -1)
		c.Set("font", textFont(s))
		c.Set("textAlign", textAlign(s.Anchor))
		c.Set("textBaseline", "middle")
		if s.Fill != nil {
			c.Set("fillStyle", css(*s.Fill))
		}
		// Each line 1.2 sizes below the one before, the lines together
		// centered on the point, so one line is on it.
		lines := strings.Split(s.Words, "\n")
		for i, line := range lines {
			y := (float64(i) - float64(len(lines)-1)/2) * 1.2 * s.Size
			if s.Fill != nil {
				c.Call("fillText", line, 0, y)
			}
			if s.Outline != nil {
				b.stroke(*s.Outline, "strokeText", line, 0, y)
			}
		}
		c.Call("restore")
	case OpPolygon:
		// Fewer than three points enclose nothing.
		if len(s.Points) >= 3 {
			c.Call("beginPath")
			c.Call("moveTo", s.Points[0].X, s.Points[0].Y)
			for _, p := range s.Points[1:] {
				c.Call("lineTo", p.X, p.Y)
			}
			c.Call("closePath")
			b.paint(s.Fill, s.Outline)
		}
	case OpCurve:
		// Fewer than three points enclose nothing.
		if n := len(s.Points); n >= 3 {
			c.Call("beginPath")
			c.Call("moveTo", s.Points[0].X, s.Points[0].Y)
			for i := range n {
				c1, c2, end := curveSegment(s.Points, i)
				c.Call("bezierCurveTo", c1.X, c1.Y, c2.X, c2.Y, end.X, end.Y)
			}
			c.Call("closePath")
			b.paint(s.Fill, s.Outline)
		}
	}
	return depth
}

// curveSegment is the edge of a curve through points from its point i to
// the next, the last back to the first, as a cubic Bézier: its two control
// points and its end. It is a closed uniform Catmull-Rom spline: with p0
// the point before i, p1 point i, p2 the next and p3 the one after, the
// controls are p1 + (p2 - p0)/6 and p2 - (p3 - p1)/6, so the edge passes
// through each point and bends there to meet the next.
func curveSegment(points []Point, i int) (c1, c2, end Point) {
	n := len(points)
	p0, p1, p2, p3 := points[(i+n-1)%n], points[i], points[(i+1)%n], points[(i+2)%n]
	c1 = Point{X: p1.X + (p2.X-p0.X)/6, Y: p1.Y + (p2.Y-p0.Y)/6}
	c2 = Point{X: p2.X - (p3.X-p1.X)/6, Y: p2.Y - (p3.Y-p1.Y)/6}
	return c1, c2, p2
}

// paint fills the path just made when it has a fill, then draws its
// outline when it has one.
func (b *Browser) paint(fill *Paint, outline *Outline) {
	if fill != nil {
		b.ctx.Set("fillStyle", css(*fill))
		b.ctx.Call("fill")
	}
	if outline != nil {
		b.stroke(*outline, "stroke")
	}
}

// stroke calls the context's method with args, edged as edge says. An
// edge of no thickness draws nothing.
func (b *Browser) stroke(edge Outline, method string, args ...any) {
	if edge.Thickness <= 0 {
		return
	}
	b.ctx.Set("strokeStyle", css(edge.Color))
	b.ctx.Set("lineWidth", edge.Thickness)
	b.ctx.Call(method, args...)
}

// css is p as a CSS color.
func css(p Paint) string {
	return fmt.Sprintf("rgb(%d, %d, %d)", p.Red, p.Green, p.Blue)
}
