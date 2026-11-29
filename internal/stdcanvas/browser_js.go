//go:build js && wasm

package stdcanvas

import (
	"fmt"
	"math"
	"math/rand/v2"
	"sync"
	"syscall/js"
	"time"
)

// tickEvery is the time between two of a Browser's ticks: 60 a second.
const tickEvery = time.Second / 60

// textFont is a text step's font: 24 units tall, in faces that have the
// letters and then the emoji.
const textFont = `24px system-ui, "Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji", sans-serif`

// Browser is a display over a JavaScript 2D drawing context (package doc,
// "In a browser"). Its input comes from Key, Pointer, Press and Stop,
// which the page calls with what its reader does (Events).
type Browser struct {
	ctx   js.Value
	ticks <-chan time.Time
	// stopTicks stops the ticker ticks comes from.
	stopTicks func()
	// closed is closed by Stop.
	closed chan struct{}

	mu             sync.Mutex
	held           map[string]bool
	mouseX, mouseY int64
	clicked        bool
	stopped        bool
}

// NewBrowser is a display drawing on ctx, a CanvasRenderingContext2D or an
// OffscreenCanvasRenderingContext2D, which ticks 60 times a second.
func NewBrowser(ctx js.Value) *Browser {
	ticker := time.NewTicker(tickEvery)
	b := newBrowser(ctx, ticker.C)
	b.stopTicks = ticker.Stop
	return b
}

// newBrowser is a display drawing on ctx whose ticks come from ticks.
func newBrowser(ctx js.Value, ticks <-chan time.Time) *Browser {
	return &Browser{ctx: ctx, ticks: ticks, stopTicks: func() {}, closed: make(chan struct{}), held: map[string]bool{}}
}

// keyFields is which of Input's held keys each key a page reports holds, by
// KeyboardEvent.code: the arrows, WASD and the space bar.
var keyFields = map[string]int{
	"ArrowLeft": 0, "KeyA": 0,
	"ArrowRight": 1, "KeyD": 1,
	"ArrowUp": 2, "KeyW": 2,
	"ArrowDown": 3, "KeyS": 3,
	"Space": 4,
}

// Key reports the key code (a KeyboardEvent.code) going down or up. A key
// Input does not hold is ignored.
func (b *Browser) Key(code string, down bool) {
	if _, ok := keyFields[code]; !ok {
		return
	}
	b.mu.Lock()
	defer b.mu.Unlock()
	if down {
		b.held[code] = true
	} else {
		delete(b.held, code)
	}
}

// Pointer reports the mouse at x, y in the canvas's pixels, from its top
// left corner, which the next input gives in stage units.
func (b *Browser) Pointer(x, y float64) {
	scale, cx, cy := fit(b.size())
	if scale <= 0 {
		return
	}
	b.mu.Lock()
	defer b.mu.Unlock()
	b.mouseX = int64(math.Round((x - cx) / scale))
	b.mouseY = int64(math.Round((cy - y) / scale))
}

// Press reports a mouse button or a touch going down, which the next input
// gives as clicked.
func (b *Browser) Press() {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.clicked = true
}

// Stop closes the display: NextInput answers false from now on, and a
// call waiting for a tick returns.
func (b *Browser) Stop() {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.stopped {
		return
	}
	b.stopped = true
	b.stopTicks()
	close(b.closed)
}

// Events is the functions a page calls with what its reader does, by
// name, as js.ValueOf takes them: key(code, down), pointer(x, y), press()
// and stop().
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
		"press": js.FuncOf(func(js.Value, []js.Value) any {
			b.Press()
			return nil
		}),
		"stop": js.FuncOf(func(js.Value, []js.Value) any {
			b.Stop()
			return nil
		}),
	}
}

// NextInput waits for the next tick and answers the input then. A tick
// due before the call, which came while the program was busy, is
// dropped, so a slow frame waits for the one after it rather than running
// behind.
func (b *Browser) NextInput() (Input, bool) {
	called := time.Now()
	for waiting := true; waiting; {
		select {
		case at := <-b.ticks:
			waiting = at.Before(called)
		case <-b.closed:
			return Input{}, false
		}
	}
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.stopped {
		return Input{}, false
	}
	var held [5]bool
	for code := range b.held {
		held[keyFields[code]] = true
	}
	in := Input{
		Left: held[0], Right: held[1], Up: held[2], Down: held[3], Space: held[4],
		MouseX: b.mouseX, MouseY: b.mouseY,
		Clicked: b.clicked,
		Random:  rand.Int64N(100),
	}
	b.clicked = false
	return in, true
}

// size is the canvas's size in pixels.
func (b *Browser) size() (w, h float64) {
	canvas := b.ctx.Get("canvas")
	return canvas.Get("width").Float(), canvas.Get("height").Float()
}

// fit is how the stage sits on a canvas w by h pixels: as large as fits
// with its shape kept, scale pixels to a unit, its centre at cx, cy.
func fit(w, h float64) (scale, cx, cy float64) {
	return math.Min(w/StageWidth, h/StageHeight), w / 2, h / 2
}

// Present clears the canvas, paints the stage white and follows the
// frame's steps on it, in stage units: the origin at the centre, y up.
// Nothing is drawn outside the stage. A Restore with no Save before it in
// the frame does nothing, and a Save left open ends with the frame.
func (b *Browser) Present(frame Frame) {
	c := b.ctx
	w, h := b.size()
	scale, cx, cy := fit(w, h)
	c.Call("save")
	c.Call("setTransform", 1, 0, 0, 1, 0, 0)
	c.Call("clearRect", 0, 0, w, h)
	c.Call("setTransform", scale, 0, 0, -scale, cx, cy)
	c.Call("beginPath")
	c.Call("rect", -StageWidth/2, -StageHeight/2, StageWidth, StageHeight)
	c.Call("clip")
	c.Set("fillStyle", "rgb(255, 255, 255)")
	c.Call("fillRect", -StageWidth/2, -StageHeight/2, StageWidth, StageHeight)
	depth := 0
	for _, s := range frame {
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
		c.Call("rotate", float64(s.Degrees)*math.Pi/180)
	case OpSize:
		c.Call("scale", float64(s.Percent)/100, float64(s.Percent)/100)
	case OpOpacity:
		c.Set("globalAlpha", float64(min(max(s.Percent, 0), 100))/100)
	case OpCircle:
		// A context refuses an arc of negative radius.
		if s.Radius > 0 {
			c.Call("beginPath")
			c.Call("arc", 0, 0, s.Radius, 0, 2*math.Pi)
			b.paint(s.Fill, s.Outline)
		}
	case OpRectangle:
		c.Call("beginPath")
		c.Call("rect", -float64(s.Width)/2, -float64(s.Height)/2, s.Width, s.Height)
		b.paint(s.Fill, s.Outline)
	case OpLine:
		if s.Thickness > 0 {
			c.Call("beginPath")
			c.Call("moveTo", 0, 0)
			c.Call("lineTo", s.X, s.Y)
			b.stroke(Stroke{Color: s.Color, Thickness: s.Thickness}, "stroke")
		}
	case OpText:
		// Upright: the stage's y grows upwards, a glyph's downwards.
		c.Call("save")
		c.Call("scale", 1, -1)
		c.Set("font", textFont)
		c.Set("textAlign", "center")
		c.Set("textBaseline", "middle")
		c.Set("fillStyle", css(s.Fill))
		c.Call("fillText", s.Words, 0, 0)
		if s.Outline != nil {
			b.stroke(*s.Outline, "strokeText", s.Words, 0, 0)
		}
		c.Call("restore")
	}
	return depth
}

// paint fills the path just made, then draws its outline when it has one.
func (b *Browser) paint(fill Paint, outline *Stroke) {
	b.ctx.Set("fillStyle", css(fill))
	b.ctx.Call("fill")
	if outline != nil {
		b.stroke(*outline, "stroke")
	}
}

// stroke calls the context's method with args, edged as edge says. An
// edge of no thickness draws nothing.
func (b *Browser) stroke(edge Stroke, method string, args ...any) {
	if edge.Thickness <= 0 {
		return
	}
	b.ctx.Set("strokeStyle", css(edge.Color))
	b.ctx.Set("lineWidth", edge.Thickness)
	b.ctx.Call(method, args...)
}

// css is p as a CSS colour.
func css(p Paint) string {
	return fmt.Sprintf("rgb(%d, %d, %d)", p.Red, p.Green, p.Blue)
}
