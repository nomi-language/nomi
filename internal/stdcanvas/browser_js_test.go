//go:build js && wasm

package stdcanvas

// The browser display against a fake 2D context that records every call
// and property set, since Node, which runs these tests
// (scripts/test-js.sh), has no canvas.

import (
	"reflect"
	"strconv"
	"strings"
	"syscall/js"
	"testing"
	"time"

	"github.com/nomi-language/nomi/rt"
)

// fakeContext is a 2D context on a canvas w by h pixels that records each
// method call as `name(args)` and each property set as `name = value`.
type fakeContext struct {
	value js.Value
	calls []string
}

func newFakeContext(w, h int) *fakeContext {
	f := &fakeContext{}
	canvas := js.ValueOf(map[string]any{"width": w, "height": h})
	handler := js.Global().Get("Object").New()
	handler.Set("get", js.FuncOf(func(_ js.Value, args []js.Value) any {
		if args[1].Type() != js.TypeString {
			return js.Undefined()
		}
		name := args[1].String()
		if name == "canvas" {
			return canvas
		}
		return js.FuncOf(func(_ js.Value, args []js.Value) any {
			parts := make([]string, len(args))
			for i, a := range args {
				parts[i] = shown(a)
			}
			f.calls = append(f.calls, name+"("+strings.Join(parts, ", ")+")")
			return nil
		})
	}))
	handler.Set("set", js.FuncOf(func(_ js.Value, args []js.Value) any {
		f.calls = append(f.calls, args[1].String()+" = "+shown(args[2]))
		return true
	}))
	f.value = js.Global().Get("Proxy").New(js.Global().Get("Object").New(), handler)
	return f
}

// shown is a recorded argument: a number in its shortest form to three
// places, a string quoted.
func shown(v js.Value) string {
	if v.Type() == js.TypeString {
		return strconv.Quote(v.String())
	}
	n := strconv.FormatFloat(v.Float(), 'f', 3, 64)
	n = strings.TrimRight(strings.TrimRight(n, "0"), ".")
	if n == "-0" {
		return "0"
	}
	return n
}

// frameStart is what every frame begins with on a 400 by 300 canvas.
var frameStart = []string{
	"save()",
	"setTransform(1, 0, 0, 1, 0, 0)",
	"clearRect(0, 0, 400, 300)",
	"setTransform(1, 0, 0, -1, 200, 150)",
	"beginPath()",
	"rect(-200, -150, 400, 300)",
	"clip()",
	`fillStyle = "rgb(255, 255, 255)"`,
	"fillRect(-200, -150, 400, 300)",
}

// on400 is steps as a frame on a stage 400 by 300 units.
func on400(steps []Step) Frame { return Frame{Stage: Stage{Width: 400, Height: 300}, Steps: steps} }

func checkCalls(t *testing.T, got, want []string) {
	t.Helper()
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Errorf("the calls were\n  %s\nwant\n  %s", strings.Join(got, "\n  "), strings.Join(want, "\n  "))
	}
}

// One frame with a step of every kind makes the calls each step's kind
// stands for, in order.
func TestBrowser_EveryStepDraws(t *testing.T) {
	ctx := newFakeContext(400, 300)
	red := Paint{Red: rt.SmallInt(255)}
	blue := Paint{Blue: rt.SmallInt(255)}
	edge := &Outline{Color: blue, Thickness: 3}
	steps := []Step{
		{Op: OpSave},
		{Op: OpMove, X: 10.5, Y: -20},
		{Op: OpTurn, Degrees: 90},
		{Op: OpScale, Wide: -0.5, Tall: 0.25},
		{Op: OpOpacity, Amount: 0.25},
		{Op: OpCircle, Radius: 30, Fill: &red},
		{Op: OpRectangle, Width: 40, Height: 10, Fill: &red, Outline: edge},
		{Op: OpLine, X: 5, Y: 6, Color: blue, Thickness: 2},
		{Op: OpText, Words: "🚀", Size: 24, Face: Face{FaceSans}, Weight: Weight{WeightRegular}, Anchor: Anchor{AnchorCenter}, Fill: &red, Outline: edge},
		{Op: OpPolygon, Points: []Point{{0, 0}, {10, 0}, {0, -10}}, Fill: &blue, Outline: edge},
		{Op: OpOval, Width: 40, Height: 10, Fill: &red},
		// A square's four corners: each edge's controls are a sixth of the
		// way along the line from the point before to the point after.
		{Op: OpCurve, Points: []Point{{0, 0}, {6, 0}, {6, 6}, {0, 6}}, Fill: &blue},
		{Op: OpRestore},
	}
	// One step of every kind: a kind added to Op without a step here fails.
	seen := map[Op]bool{}
	for _, s := range steps {
		seen[s.Op] = true
	}
	for op := OpSave; op.known(); op++ {
		if !seen[op] {
			t.Errorf("no step of kind %s", op)
		}
	}
	newBrowser(ctx.value, nil).Present(on400(steps))
	checkCalls(t, ctx.calls, append(append([]string{}, frameStart...),
		"save()",
		"translate(10.5, -20)",
		"rotate(1.571)",
		"scale(-0.5, 0.25)",
		"globalAlpha = 0.25",
		"beginPath()",
		"arc(0, 0, 30, 0, 6.283)",
		`fillStyle = "rgb(255, 0, 0)"`,
		"fill()",
		"beginPath()",
		"rect(-20, -5, 40, 10)",
		`fillStyle = "rgb(255, 0, 0)"`,
		"fill()",
		`strokeStyle = "rgb(0, 0, 255)"`,
		"lineWidth = 3",
		"stroke()",
		"beginPath()",
		"moveTo(0, 0)",
		"lineTo(5, 6)",
		`strokeStyle = "rgb(0, 0, 255)"`,
		"lineWidth = 2",
		"stroke()",
		"save()",
		"scale(1, -1)",
		`font = "24px system-ui, \"Apple Color Emoji\", \"Segoe UI Emoji\", \"Noto Color Emoji\", sans-serif"`,
		`textAlign = "center"`,
		`textBaseline = "middle"`,
		`fillStyle = "rgb(255, 0, 0)"`,
		`fillText("🚀", 0, 0)`,
		`strokeStyle = "rgb(0, 0, 255)"`,
		"lineWidth = 3",
		`strokeText("🚀", 0, 0)`,
		"restore()",
		"beginPath()",
		"moveTo(0, 0)",
		"lineTo(10, 0)",
		"lineTo(0, -10)",
		"closePath()",
		`fillStyle = "rgb(0, 0, 255)"`,
		"fill()",
		`strokeStyle = "rgb(0, 0, 255)"`,
		"lineWidth = 3",
		"stroke()",
		"beginPath()",
		"ellipse(0, 0, 20, 5, 0, 0, 6.283)",
		`fillStyle = "rgb(255, 0, 0)"`,
		"fill()",
		"beginPath()",
		"moveTo(0, 0)",
		"bezierCurveTo(1, -1, 5, -1, 6, 0)",
		"bezierCurveTo(7, 1, 7, 5, 6, 6)",
		"bezierCurveTo(5, 7, 1, 7, 0, 6)",
		"bezierCurveTo(-1, 5, -1, 1, 0, 0)",
		"closePath()",
		`fillStyle = "rgb(0, 0, 255)"`,
		"fill()",
		"restore()",
		"restore()",
	))
}

// A text step's font is its slant, its weight, its size and its face's
// families, the emoji's among them; its alignment is the context's; and
// each of its lines is drawn 1.2 sizes below the one before, the lines
// centered on the point. A text of no size draws nothing.
func TestBrowser_TextTakesItsStyleAndItsLines(t *testing.T) {
	ctx := newFakeContext(400, 300)
	red := Paint{Red: rt.SmallInt(255)}
	edge := &Outline{Color: red, Thickness: 1}
	newBrowser(ctx.value, nil).Present(on400([]Step{
		{Op: OpText, Words: "one\ntwo", Size: 30, Face: Face{FaceSerif}, Weight: Weight{WeightBold}, Italic: true, Anchor: Anchor{AnchorLeft}, Fill: &red, Outline: edge},
		{Op: OpText, Words: "a\nb\nc", Size: 10, Face: Face{FaceMonospace}, Weight: Weight{WeightRegular}, Anchor: Anchor{AnchorRight}, Fill: &red},
		{Op: OpText, Words: "none", Size: 0, Face: Face{FaceSans}, Weight: Weight{WeightRegular}, Anchor: Anchor{AnchorCenter}, Fill: &red},
	}))
	checkCalls(t, ctx.calls, append(append([]string{}, frameStart...),
		"save()",
		"scale(1, -1)",
		`font = "italic bold 30px ui-serif, Georgia, \"Apple Color Emoji\", \"Segoe UI Emoji\", \"Noto Color Emoji\", serif"`,
		`textAlign = "left"`,
		`textBaseline = "middle"`,
		`fillStyle = "rgb(255, 0, 0)"`,
		`fillText("one", 0, -18)`,
		`strokeStyle = "rgb(255, 0, 0)"`,
		"lineWidth = 1",
		`strokeText("one", 0, -18)`,
		`fillText("two", 0, 18)`,
		`strokeStyle = "rgb(255, 0, 0)"`,
		"lineWidth = 1",
		`strokeText("two", 0, 18)`,
		"restore()",
		"save()",
		"scale(1, -1)",
		`font = "10px ui-monospace, Menlo, Consolas, \"Apple Color Emoji\", \"Segoe UI Emoji\", \"Noto Color Emoji\", monospace"`,
		`textAlign = "right"`,
		`textBaseline = "middle"`,
		`fillStyle = "rgb(255, 0, 0)"`,
		`fillText("a", 0, -12)`,
		`fillText("b", 0, 0)`,
		`fillText("c", 0, 12)`,
		"restore()",
		"restore()",
	))
}

// A shape with no fill is never filled: only its outline is drawn, and a
// text with no fill is only stroked.
func TestBrowser_AShapeWithNoFillDrawsOnlyItsOutline(t *testing.T) {
	ctx := newFakeContext(400, 300)
	white := &Outline{Color: Paint{Red: rt.SmallInt(255), Green: rt.SmallInt(255), Blue: rt.SmallInt(255)}, Thickness: 2}
	newBrowser(ctx.value, nil).Present(on400([]Step{
		{Op: OpCircle, Radius: 30, Outline: white},
		{Op: OpText, Words: "hi", Size: 24, Face: Face{FaceSans}, Weight: Weight{WeightRegular}, Anchor: Anchor{AnchorCenter}, Outline: white},
		{Op: OpOval, Width: 4, Height: 2},
	}))
	checkCalls(t, ctx.calls, append(append([]string{}, frameStart...),
		"beginPath()",
		"arc(0, 0, 30, 0, 6.283)",
		`strokeStyle = "rgb(255, 255, 255)"`,
		"lineWidth = 2",
		"stroke()",
		"save()",
		"scale(1, -1)",
		`font = "24px system-ui, \"Apple Color Emoji\", \"Segoe UI Emoji\", \"Noto Color Emoji\", sans-serif"`,
		`textAlign = "center"`,
		`textBaseline = "middle"`,
		`strokeStyle = "rgb(255, 255, 255)"`,
		"lineWidth = 2",
		`strokeText("hi", 0, 0)`,
		"restore()",
		"beginPath()",
		"ellipse(0, 0, 2, 1, 0, 0, 6.283)",
		"restore()",
	))
}

// Nested Saves restore in turn, a Restore with no Save in the frame does
// nothing, and a Save left open is closed with the frame, so no frame
// leaves a change for the next.
func TestBrowser_SavesNestAndBalance(t *testing.T) {
	ctx := newFakeContext(400, 300)
	b := newBrowser(ctx.value, nil)
	b.Present(on400([]Step{
		{Op: OpSave},
		{Op: OpMove, X: 1, Y: 2},
		{Op: OpSave},
		{Op: OpTurn, Degrees: 180},
		{Op: OpRestore},
		{Op: OpRestore},
		{Op: OpRestore},
		{Op: OpSave},
		{Op: OpSave},
		{Op: OpScale, Wide: 2, Tall: 2},
	}))
	checkCalls(t, ctx.calls, append(append([]string{}, frameStart...),
		"save()",
		"translate(1, 2)",
		"save()",
		"rotate(3.142)",
		"restore()",
		"restore()",
		"save()",
		"save()",
		"scale(2, 2)",
		"restore()",
		"restore()",
		"restore()",
	))
	saves, restores := 0, 0
	for _, c := range ctx.calls {
		saves += strings.Count(c, "save()")
		restores += strings.Count(c, "restore()")
	}
	if saves != restores {
		t.Errorf("%d saves and %d restores", saves, restores)
	}
}

// A circle of no radius, an oval of no width or height, a polygon or a
// curve of fewer than three points and an edge of no thickness draw
// nothing, and an opacity past its range is held to it.
func TestBrowser_NothingToDrawMakesNoCall(t *testing.T) {
	ctx := newFakeContext(400, 300)
	black := &Paint{}
	newBrowser(ctx.value, nil).Present(on400([]Step{
		{Op: OpCircle, Radius: -4, Fill: black},
		{Op: OpLine, X: 1, Y: 1, Thickness: 0},
		{Op: OpOval, Width: 0, Height: 2, Fill: black},
		{Op: OpOval, Width: 3, Height: -1, Fill: black},
		{Op: OpOpacity, Amount: 1.5},
		{Op: OpCircle, Radius: 2, Fill: black, Outline: &Outline{Thickness: 0}},
		{Op: OpPolygon, Points: []Point{{1, 1}, {2, 2}}, Fill: black},
		{Op: OpPolygon, Fill: black},
		{Op: OpCurve, Points: []Point{{1, 1}, {2, 2}}, Fill: black},
	}))
	checkCalls(t, ctx.calls, append(append([]string{}, frameStart...),
		"globalAlpha = 1",
		"beginPath()",
		"arc(0, 0, 2, 0, 6.283)",
		`fillStyle = "rgb(0, 0, 0)"`,
		"fill()",
		"restore()",
	))
}

// The stage is as large as the canvas holds with its shape kept, and
// centered on it, whatever its own shape.
func TestBrowser_TheStageFitsTheCanvas(t *testing.T) {
	for _, c := range []struct {
		w, h   int
		stage  Stage
		want   string
		bounds string
	}{
		{400, 300, Stage{400, 300}, "setTransform(1, 0, 0, -1, 200, 150)", "rect(-200, -150, 400, 300)"},
		{800, 300, Stage{400, 300}, "setTransform(1, 0, 0, -1, 400, 150)", "rect(-200, -150, 400, 300)"},
		{400, 600, Stage{400, 300}, "setTransform(1, 0, 0, -1, 200, 300)", "rect(-200, -150, 400, 300)"},
		{800, 600, Stage{400, 300}, "setTransform(2, 0, 0, -2, 400, 300)", "rect(-200, -150, 400, 300)"},
		{200, 300, Stage{400, 300}, "setTransform(0.5, 0, 0, -0.5, 100, 150)", "rect(-200, -150, 400, 300)"},
		// A wide stage on a canvas of play's shape, and a tall one.
		{400, 300, Stage{640, 360}, "setTransform(0.625, 0, 0, -0.625, 200, 150)", "rect(-320, -180, 640, 360)"},
		{400, 300, Stage{100, 200}, "setTransform(1.5, 0, 0, -1.5, 200, 150)", "rect(-50, -100, 100, 200)"},
	} {
		ctx := newFakeContext(c.w, c.h)
		newBrowser(ctx.value, nil).Present(Frame{Stage: c.stage})
		if len(ctx.calls) < 6 || ctx.calls[3] != c.want || ctx.calls[5] != c.bounds {
			t.Errorf("%d by %d, stage %v: the calls were %q, want the stage's transform %s and its bounds %s", c.w, c.h, c.stage, ctx.calls, c.want, c.bounds)
			continue
		}
		if want := "clearRect(0, 0, " + strconv.Itoa(c.w) + ", " + strconv.Itoa(c.h) + ")"; ctx.calls[2] != want {
			t.Errorf("%d by %d: %s, want %s", c.w, c.h, ctx.calls[2], want)
		}
	}
	// A stage of no area, as a frame with no text has, only clears.
	ctx := newFakeContext(400, 300)
	newBrowser(ctx.value, nil).Present(Frame{})
	checkCalls(t, ctx.calls, []string{"save()", "setTransform(1, 0, 0, 1, 0, 0)", "clearRect(0, 0, 400, 300)", "restore()"})
}

// A display whose page follows the stage tells it of each new stage, and
// gives its canvas the stage's shape at its width first; one that does not
// keeps its canvas as it is. Resize draws the last frame again at the new
// size.
func TestBrowser_TheCanvasTakesTheStagesShape(t *testing.T) {
	ctx := newFakeContext(800, 800)
	b := newBrowser(ctx.value, nil)
	var heard []Stage
	b.OnStage(func(s Stage) { heard = append(heard, s) })
	b.Present(Frame{Stage: Stage{400, 300}})
	b.Present(Frame{Stage: Stage{400, 300}})
	if w, h := b.size(); w != 800 || h != 600 || len(heard) != 1 || heard[0] != (Stage{400, 300}) {
		t.Errorf("after two frames on a 400 by 300 stage the canvas is %v by %v and the page heard %v; want 800 by 600 and one stage", w, h, heard)
	}
	b.Present(Frame{Stage: Stage{100, 100}})
	if w, h := b.size(); w != 800 || h != 800 || len(heard) != 2 {
		t.Errorf("after a square stage the canvas is %v by %v and the page heard %v", w, h, heard)
	}

	plain := newFakeContext(800, 800)
	newBrowser(plain.value, nil).Present(Frame{Stage: Stage{400, 300}})
	if plain.calls[3] != "setTransform(2, 0, 0, -2, 400, 400)" {
		t.Errorf("a display with no page to tell reshaped its canvas: %q", plain.calls[3])
	}

	ctx.calls = nil
	b.Resize(200, 200)
	if w, h := b.size(); w != 200 || h != 200 || len(ctx.calls) < 4 || ctx.calls[3] != "setTransform(2, 0, 0, -2, 100, 100)" {
		t.Errorf("after Resize the canvas is %v by %v and the calls were %q; want the last frame drawn again at 200 by 200", w, h, ctx.calls)
	}
}

// browserWithTicks is a display on an 800 by 600 canvas, showing a stage
// 400 by 300, and the channel its ticks come from, which holds one as a
// ticker's does.
func browserWithTicks() (*Browser, chan time.Time) {
	ticks := make(chan time.Time, 1)
	b := newBrowser(newFakeContext(800, 600).value, ticks)
	b.Present(Frame{Stage: Stage{400, 300}})
	return b, ticks
}

// fresh is a tick due after the NextInput it is sent to was called, and
// stale one due before.
func fresh() time.Time { return time.Now().Add(time.Hour) }
func stale() time.Time { return time.Now().Add(-time.Hour) }

// next sends a tick and answers the input NextInput gives for it.
func next(t *testing.T, b *Browser, ticks chan time.Time) Input {
	t.Helper()
	ticks <- fresh()
	in, ok := b.NextInput()
	if !ok {
		t.Fatal("NextInput reported closed")
	}
	return in
}

// The input at a tick holds every key down then, by its code and in order,
// the pointer in stage units, whether the button is held, and whether it
// went down since the tick before.
func TestBrowser_TheInputIsTheStateAtTheTick(t *testing.T) {
	b, ticks := browserWithTicks()
	if in := next(t, b, ticks); !reflect.DeepEqual(in, nothing()) {
		t.Errorf("before any event: %+v", in)
	}

	b.Key("KeyW", true)
	b.Key("Space", true)
	b.Key("Digit1", true)
	b.Key("ShiftLeft", true)
	b.Key("", true)
	if in := next(t, b, ticks); !reflect.DeepEqual(in.Keys, []string{"Digit1", "KeyW", "ShiftLeft", "Space"}) {
		t.Errorf("four keys down: %q", in.Keys)
	}
	b.Key("KeyW", false)
	b.Key("Space", false)
	b.Key("Space", true)
	if in := next(t, b, ticks); !reflect.DeepEqual(in.Keys, []string{"Digit1", "ShiftLeft", "Space"}) {
		t.Errorf("W up, space up and down again: %q", in.Keys)
	}
	b.LetGo()
	if in := next(t, b, ticks); len(in.Keys) != 0 {
		t.Errorf("after letting go: %q", in.Keys)
	}

	// The canvas is 800 by 600, two pixels to a unit, the center at 400,
	// 300 and y up.
	b.Pointer(600, 100)
	b.Button(true)
	in := next(t, b, ticks)
	if in.PointerX != 100 || in.PointerY != 100 || !in.PointerDown || !in.PointerPressed {
		t.Errorf("a press at pixel 600, 100: %+v, want 100, 100, down and pressed", in)
	}
	b.Pointer(0, 600)
	if in := next(t, b, ticks); in.PointerX != -200 || in.PointerY != -150 || !in.PointerDown || in.PointerPressed {
		t.Errorf("the next tick, held at the bottom left: %+v, want -200, -150, down and the press gone", in)
	}
	b.Button(false)
	if in := next(t, b, ticks); in.PointerDown || in.PointerPressed {
		t.Errorf("after the button came up: %+v", in)
	}
	// A press and release between two ticks is a press, with the button up.
	b.Button(true)
	b.Button(false)
	if in := next(t, b, ticks); in.PointerDown || !in.PointerPressed {
		t.Errorf("a click between ticks: %+v, want pressed and not down", in)
	}
	b.Button(true)
	b.LetGo()
	if in := next(t, b, ticks); in.PointerDown {
		t.Errorf("letting go leaves the button down: %+v", in)
	}

	// A wider stage on the same canvas: 640 units across 800 pixels.
	b.Present(Frame{Stage: Stage{640, 360}})
	b.Pointer(800, 300)
	if in := next(t, b, ticks); in.PointerX != 320 || in.PointerY != 0 {
		t.Errorf("the right edge of a 640 by 360 stage: %+v, want 320, 0", in)
	}
	// A pixel is part of a unit there, and the pointer is not rounded.
	b.Pointer(401, 299)
	if in := next(t, b, ticks); in.PointerX != 0.8 || in.PointerY != 0.8 {
		t.Errorf("a pixel right of and above the center of a 640 by 360 stage: %+v, want 0.8, 0.8", in)
	}
}

// A key is pressed at the first tick after it went down and at no other:
// held, or repeated by the keyboard's auto-repeat, it is not pressed
// again; let go and pressed again, it is. A key pressed and let go between
// two ticks is pressed at the next one and not held, as a click between
// two ticks is pressed and not down.
func TestBrowser_AKeyIsPressedAtItsFirstTickAlone(t *testing.T) {
	b, ticks := browserWithTicks()
	check := func(what string, keys, pressed []string) {
		t.Helper()
		if in := next(t, b, ticks); !reflect.DeepEqual(in.Keys, keys) || !reflect.DeepEqual(in.KeysPressed, pressed) {
			t.Errorf("%s: held %q and pressed %q, want held %q and pressed %q", what, in.Keys, in.KeysPressed, keys, pressed)
		}
	}
	empty := []string{}

	b.Key("Space", true)
	b.Key("KeyW", true)
	check("two keys down", []string{"KeyW", "Space"}, []string{"KeyW", "Space"})
	check("the two held", []string{"KeyW", "Space"}, empty)
	// The browser repeats a held key's keydown.
	b.Key("Space", true)
	b.Key("Space", true)
	check("Space repeated", []string{"KeyW", "Space"}, empty)
	b.Key("Space", false)
	check("Space let go", []string{"KeyW"}, empty)
	b.Key("Space", true)
	check("Space pressed again", []string{"KeyW", "Space"}, []string{"Space"})

	// Down and up between two ticks.
	b.Key("Enter", true)
	b.Key("Enter", false)
	check("Enter tapped", []string{"KeyW", "Space"}, []string{"Enter"})
	check("the tick after the tap", []string{"KeyW", "Space"}, empty)
	// Tapped twice between two ticks: one press.
	b.Key("Enter", true)
	b.Key("Enter", false)
	b.Key("Enter", true)
	check("Enter tapped twice and held", []string{"Enter", "KeyW", "Space"}, []string{"Enter"})

	// A press not yet reported outlasts letting go, as the button's does.
	b.LetGo()
	b.Key("KeyQ", true)
	b.LetGo()
	check("Q pressed, then everything let go", empty, []string{"KeyQ"})
}

// A seek's replay answers each tick it passes with the keys pressed at
// that tick in the run, and so does a display that follows the one that
// ran, in its own replay.
func TestBrowser_ASeekReplaysTheKeysPressed(t *testing.T) {
	ticks := make(chan time.Time, 1)
	clock := newClock(ticks)
	b := clock.Browser(newFakeContext(800, 600).value)
	b.Record()
	b.Key("KeyW", true)
	first := next(t, b, ticks)
	second := next(t, b, ticks)
	b.Key("Enter", true)
	b.Key("Enter", false)
	third := next(t, b, ticks)
	next(t, b, ticks)
	live := []Input{first, second, third}
	if !reflect.DeepEqual(first.KeysPressed, []string{"KeyW"}) || len(second.KeysPressed) != 0 || !reflect.DeepEqual(third.KeysPressed, []string{"Enter"}) {
		t.Fatalf("the live ticks pressed %q, %q and %q", first.KeysPressed, second.KeysPressed, third.KeysPressed)
	}

	// Back to tick 3 from tick 4: the program ends and runs again, and its
	// first three inputs are the record's.
	b.Seek(3)
	if _, open := b.NextInput(); open {
		t.Fatal("NextInput after a seek back answered an input")
	}
	if !b.Ended() {
		t.Fatal("a seek back did not run the program again")
	}
	for n, want := range live {
		if in, open := b.NextInput(); !open || !reflect.DeepEqual(in, want) {
			t.Errorf("the replay's tick %d answered %+v, want the run's %+v", n+1, in, want)
		}
	}

	// A follower joins and seeks to the same tick: it replays the lead's
	// record, and never its own keys.
	g := clock.Browser(newFakeContext(800, 600).value)
	g.Follow(b)
	g.Key("KeyZ", true)
	g.Seek(3)
	for n, want := range live {
		if in, open := g.NextInput(); !open || !reflect.DeepEqual(in, want) {
			t.Errorf("the follower's tick %d answered %+v, want its lead's %+v", n+1, in, want)
		}
	}
	g.Stop()
	b.Stop()
}

// A tick that came while the program was busy is dropped: NextInput waits
// for the one after it.
func TestBrowser_AMissedTickIsNotQueued(t *testing.T) {
	b, ticks := browserWithTicks()
	ticks <- stale()
	done := make(chan bool)
	go func() {
		_, ok := b.NextInput()
		done <- ok
	}()
	// The send waits until NextInput has taken the stale tick.
	ticks <- fresh()
	if !<-done {
		t.Fatal("NextInput reported closed")
	}
	if len(ticks) != 0 {
		t.Error("NextInput answered the stale tick and left the fresh one")
	}
}

// After Stop, NextInput answers closed, and a call waiting for a tick
// returns.
func TestBrowser_StopCloses(t *testing.T) {
	b, ticks := browserWithTicks()
	done := make(chan bool)
	go func() {
		_, ok := b.NextInput()
		done <- ok
	}()
	time.Sleep(time.Millisecond)
	b.Stop()
	if <-done {
		t.Error("a NextInput waiting when the display stopped answered an input")
	}
	ticks <- fresh()
	if _, ok := b.NextInput(); ok {
		t.Error("NextInput after Stop answered an input")
	}
	b.Stop()
}

// A paused display holds the program in NextInput, whether the pause
// began before the call or while it waited: a tick during the pause
// answers nothing. Keys and the button held when it began are let go, and
// those that change during it are ignored. After Resume the held call
// answers at the first tick after it, once for the whole pause, with
// nothing held but the press it had not yet reported.
func TestBrowser_APauseHoldsTheProgram(t *testing.T) {
	b, ticks := browserWithTicks()
	// nextIn starts a NextInput and answers what it gives.
	nextIn := func() chan Input {
		done := make(chan Input, 1)
		go func() {
			in, ok := b.NextInput()
			if !ok {
				t.Error("a paused NextInput reported closed")
			}
			done <- in
		}()
		return done
	}
	held := func(done chan Input) {
		t.Helper()
		time.Sleep(time.Millisecond)
		select {
		case in := <-done:
			t.Fatalf("a paused display answered an input: %+v", in)
		default:
		}
	}

	// Paused before the call: the tick from the pause stays unread.
	b.Key("KeyW", true)
	b.Button(true)
	b.Pause()
	b.Key("KeyA", true)
	b.Button(true)
	done := nextIn()
	ticks <- time.Now()
	held(done)
	b.Resume()
	// The tick from the pause is dropped (the send waits until NextInput
	// has taken it), and the next one answers.
	ticks <- fresh()
	in := <-done
	if len(in.Keys) != 0 || in.PointerDown || !in.PointerPressed {
		t.Errorf("after the pause: %+v, want nothing held and the press from before it", in)
	}
	if len(ticks) != 0 {
		t.Error("NextInput answered the tick from the pause and left the fresh one")
	}
	b.Key("KeyA", true)
	if in := next(t, b, ticks); !reflect.DeepEqual(in.Keys, []string{"KeyA"}) || in.PointerPressed {
		t.Errorf("the tick after: %+v, want KeyA held and no press", in)
	}

	// Paused while the call waits: the tick it takes during the pause
	// answers nothing.
	done = nextIn()
	time.Sleep(time.Millisecond)
	b.Pause()
	ticks <- fresh()
	// The send waits until NextInput has taken the first tick.
	ticks <- time.Now()
	held(done)
	b.Resume()
	ticks <- fresh()
	if in := <-done; len(in.Keys) != 0 {
		t.Errorf("after a pause that began in the call: %+v, want nothing held", in)
	}
}

// A paused display ends when it is stopped: the call held by the pause
// answers closed.
func TestBrowser_StopEndsAPause(t *testing.T) {
	b, ticks := browserWithTicks()
	b.Pause()
	done := make(chan bool)
	go func() {
		_, ok := b.NextInput()
		done <- ok
	}()
	time.Sleep(time.Millisecond)
	b.Stop()
	if <-done {
		t.Error("a NextInput held by a pause answered an input after Stop")
	}
	b.Resume()
	ticks <- fresh()
	if _, ok := b.NextInput(); ok {
		t.Error("NextInput after Stop and Resume answered an input")
	}
}

// The functions a page calls reach the display.
func TestBrowser_EventsReachTheInput(t *testing.T) {
	b, ticks := browserWithTicks()
	page := js.ValueOf(b.Events())
	page.Call("key", "KeyQ", true)
	page.Call("key", "Enter", true)
	page.Call("key", "Enter", false)
	page.Call("pointer", 400, 300)
	page.Call("button", true)
	page.Call("key", 3)
	if in := next(t, b, ticks); !reflect.DeepEqual(in.Keys, []string{"KeyQ"}) || !in.PointerDown || !in.PointerPressed || in.PointerX != 0 || in.PointerY != 0 {
		t.Errorf("after key, pointer and button: %+v", in)
	}
	page.Call("letGo")
	if in := next(t, b, ticks); len(in.Keys) != 0 || in.PointerDown {
		t.Errorf("after letGo: %+v", in)
	}
	page.Call("key", "KeyQ", true)
	page.Call("pause")
	page.Call("key", "KeyZ", true)
	page.Call("resume")
	if in := next(t, b, ticks); len(in.Keys) != 0 {
		t.Errorf("after a pause: %+v", in)
	}
	page.Call("resize", 400, 300)
	if w, h := b.size(); w != 400 || h != 300 {
		t.Errorf("after resize the canvas is %v by %v", w, h)
	}
	page.Call("stop")
	if _, ok := b.NextInput(); ok {
		t.Error("after stop the display answered an input")
	}
}

// gamepad is a controller as a page hands it to pads: a Gamepad's index
// and mapping, its axes, and its buttons' values and whether each is
// pressed, with the buttons at down pressed all the way.
func gamepad(index int, mapping string, axes []any, down ...int) map[string]any {
	values, pressed := make([]any, 17), make([]any, 17)
	for i := range values {
		values[i], pressed[i] = 0, false
	}
	for _, b := range down {
		values[b], pressed[b] = 1, true
	}
	return map[string]any{"index": index, "mapping": mapping, "axes": axes, "values": values, "pressed": pressed}
}

// The controllers a page hands pads reach the input at the next tick: the
// standard ones alone, in order of slot, their sticks read y up past the
// dead zone, a button pressed at its first tick alone, and a trigger by
// its value. A pause presses nothing, and letGo, the canvas losing the
// keys, leaves a controller as it is.
func TestBrowser_ControllersReachTheInput(t *testing.T) {
	b, ticks := browserWithTicks()
	page := js.ValueOf(b.Events())
	pad := gamepad(1, "standard", []any{0, -1, 0.1, 0}, 0, 13)
	pad["values"].([]any)[7] = 0.5
	page.Call("pads", []any{pad, gamepad(0, "", []any{}, 0), gamepad(3, "standard", []any{})})
	want := []Controller{
		{Slot: 1, LeftY: 1, RightTrigger: 0.5, Buttons: []int{0, 13}, ButtonsPressed: []int{0, 13}},
		{Slot: 3, Buttons: []int{}, ButtonsPressed: []int{}},
	}
	if in := next(t, b, ticks); !reflect.DeepEqual(in.Controllers, want) {
		t.Errorf("two standard controllers and one not:\n%+v\nwant\n%+v", in.Controllers, want)
	}
	want[0].ButtonsPressed = []int{}
	page.Call("letGo")
	if in := next(t, b, ticks); !reflect.DeepEqual(in.Controllers, want) {
		t.Errorf("the next tick, after letGo:\n%+v\nwant\n%+v", in.Controllers, want)
	}

	page.Call("pause")
	page.Call("pads", []any{gamepad(1, "standard", []any{}, 0, 2)})
	page.Call("resume")
	if in := next(t, b, ticks); len(in.Controllers) != 1 || !reflect.DeepEqual(in.Controllers[0].Buttons, []int{0, 2}) || len(in.Controllers[0].ButtonsPressed) != 0 {
		t.Errorf("West down during a pause: %+v, want it held and not pressed", in.Controllers)
	}
	page.Call("pads", []any{})
	if in := next(t, b, ticks); len(in.Controllers) != 0 {
		t.Errorf("every controller gone: %+v", in.Controllers)
	}
	// A page with no list, or a list of what is no controller, hands none.
	page.Call("pads")
	page.Call("pads", []any{3, map[string]any{"mapping": "standard"}})
	if in := next(t, b, ticks); len(in.Controllers) != 0 {
		t.Errorf("no controllers handed over: %+v", in.Controllers)
	}
}

// A seek's replay answers each tick it passes with the controllers of that
// tick in the run, their presses among them.
func TestBrowser_ASeekReplaysTheControllers(t *testing.T) {
	ticks := make(chan time.Time, 1)
	b := newClock(ticks).Browser(newFakeContext(800, 600).value)
	b.Record()
	b.Pads([]Pad{standardPad(0, []float64{1, 0}, 0)})
	first := next(t, b, ticks)
	second := next(t, b, ticks)
	b.Pads([]Pad{standardPad(0, []float64{0, 1}, 9)})
	third := next(t, b, ticks)
	b.Pads(nil)
	next(t, b, ticks)
	live := []Input{first, second, third}
	if !reflect.DeepEqual(first.Controllers[0].ButtonsPressed, []int{0}) || len(second.Controllers[0].ButtonsPressed) != 0 ||
		!reflect.DeepEqual(third.Controllers[0].ButtonsPressed, []int{9}) || third.Controllers[0].LeftY != -1 {
		t.Fatalf("the live ticks answered %+v", live)
	}

	b.Seek(3)
	if _, open := b.NextInput(); open {
		t.Fatal("NextInput after a seek back answered an input")
	}
	if !b.Ended() {
		t.Fatal("a seek back did not run the program again")
	}
	for n, want := range live {
		if in, open := b.NextInput(); !open || !reflect.DeepEqual(in, want) {
			t.Errorf("the replay's tick %d answered %+v, want the run's %+v", n+1, in, want)
		}
	}
	b.Stop()
}

// beep is a square tone of hertz begun at the tick began.
func beep(began int64, hertz float64) Playing {
	return Playing{Began: rt.SmallInt(began), Voices: []Voice{{Length: 0.1, Source: "square", Hertz: hertz, Volume: 1, Gains: [][]Gain{}}}}
}

// hearing has b's page keep each sound event it hears.
func hearing(b *Browser) *[]SoundEvent {
	heard := &[]SoundEvent{}
	b.OnSounds(func(e SoundEvent) { *heard = append(*heard, e) })
	return heard
}

// checkHeard checks that the page heard want since it last looked, and
// forgets it.
func checkHeard(t *testing.T, heard *[]SoundEvent, what string, want ...SoundEvent) {
	t.Helper()
	if len(*heard) != len(want) || len(want) > 0 && !reflect.DeepEqual(*heard, want) {
		t.Errorf("%s: the page heard %+v, want %+v", what, *heard, want)
	}
	*heard = nil
}

// What sounds reaches the page at the next frame drawn: a new sound with
// the next id, the same sound again with nothing, a sound left out as a
// stop, and a sound changed at the same tick as a stop of its old id and a
// start under a new one. A sound that came and went between two frames is
// never heard. The event reaches the page as the object it reads.
func TestBrowser_SoundsReachThePageAtTheNextFrame(t *testing.T) {
	b := newBrowser(newFakeContext(400, 300).value, nil)
	heard := hearing(b)
	frame := on400(nil)
	slide := 880.0
	a := Playing{Began: rt.SmallInt(0), Voices: []Voice{
		{Length: 0.25, Source: "triangle", Hertz: 440, SlideTo: &slide, Volume: 0.5, Gains: [][]Gain{{{At: 0, Level: 1}, {At: 0.25, Level: 0}}}},
		{Start: 0.125, Length: 0.5, Source: "noise", Volume: 1, Gains: [][]Gain{}},
	}}
	b.Sounding([]Playing{a})
	b.Present(frame)
	checkHeard(t, heard, "a sound begins", SoundEvent{Start: []Sound{{ID: 1, Playing: a}}})

	b.Sounding([]Playing{a})
	b.Present(frame)
	checkHeard(t, heard, "the same sound again")

	b.Sounding([]Playing{a, beep(5, 440)})
	b.Present(frame)
	checkHeard(t, heard, "a second sound", SoundEvent{Start: []Sound{{ID: 2, Playing: beep(5, 440)}}})

	b.Sounding([]Playing{beep(5, 440)})
	b.Present(frame)
	checkHeard(t, heard, "the first sound left out", SoundEvent{Stop: []int{1}})

	b.Sounding([]Playing{beep(5, 660)})
	b.Present(frame)
	checkHeard(t, heard, "the sound changed at its tick", SoundEvent{Stop: []int{2}, Start: []Sound{{ID: 3, Playing: beep(5, 660)}}})

	b.Sounding([]Playing{beep(5, 660), beep(6, 440)})
	b.Sounding([]Playing{beep(5, 660)})
	b.Present(frame)
	checkHeard(t, heard, "a sound that came and went between frames")

	e := SoundEvent{Tick: 137, Stop: []int{3, 4}, Start: []Sound{{ID: 5, Playing: a}}}
	want := map[string]any{"tick": 137, "reset": false, "stop": []any{3, 4}, "start": []any{map[string]any{
		"id": 5, "began": int64(0), "voices": []any{
			map[string]any{"start": 0.0, "length": 0.25, "source": "triangle", "hertz": 440.0, "slideTo": 880.0, "volume": 0.5,
				"gains": []any{[]any{[]any{0.0, 1.0}, []any{0.25, 0.0}}}},
			map[string]any{"start": 0.125, "length": 0.5, "source": "noise", "slideTo": nil, "volume": 1.0, "gains": []any{}},
		},
	}}}
	if got := e.Value(); !reflect.DeepEqual(got, want) {
		t.Errorf("the page reads\n%#v\nwant\n%#v", got, want)
	}
	if v := js.ValueOf(e.Value()); v.Get("start").Index(0).Get("voices").Index(1).Get("slideTo").Type() != js.TypeNull {
		t.Errorf("noise's slideTo is %v, want null", v.Get("start").Index(0).Get("voices").Index(1).Get("slideTo"))
	}
}

// A sound handed over alone reaches the page at once, with no frame
// drawn, each one as the program hands it over, and nothing once the
// display has stopped. The page reads it as an object with js.ValueOf.
func TestBrowser_APlayedSoundReachesThePageAtOnce(t *testing.T) {
	b := newBrowser(newFakeContext(400, 300).value, nil)
	var heard []Played
	b.OnPlay(func(p Played) { heard = append(heard, p) })
	first := Played{Seconds: 0.2, Voices: []Voice{beep(0, 440).Voices[0]}}
	second := Played{Seconds: 0.5, Voices: []Voice{beep(0, 660).Voices[0]}}
	b.Play(first)
	b.Play(second)
	if !reflect.DeepEqual(heard, []Played{first, second}) {
		t.Errorf("the page heard %#v, want the two sounds in order", heard)
	}
	if v := js.ValueOf(second.Value()); v.Get("seconds").Float() != 0.5 || v.Get("voices").Index(0).Get("hertz").Float() != 660 {
		t.Errorf("the page reads %v", v)
	}
	b.Stop()
	b.Play(first)
	if len(heard) != 2 {
		t.Errorf("a stopped display told the page of a sound: %#v", heard[2:])
	}
}

// The page hears nothing while the program is paused. At the first frame
// drawn after it goes on it hears a reset that starts every sound sounding
// then, each with the id it had, or nothing when none sounds.
func TestBrowser_SoundsAfterAPauseAreAReset(t *testing.T) {
	b := newBrowser(newFakeContext(400, 300).value, nil)
	heard := hearing(b)
	frame := on400(nil)
	b.Sounding([]Playing{beep(0, 440)})
	b.Present(frame)
	checkHeard(t, heard, "before the pause", SoundEvent{Start: []Sound{{ID: 1, Playing: beep(0, 440)}}})

	b.Pause()
	b.Sounding([]Playing{beep(0, 440), beep(3, 660)})
	b.Present(frame)
	checkHeard(t, heard, "a frame while paused")
	b.Resume()
	b.Present(frame)
	checkHeard(t, heard, "the first frame after the pause", SoundEvent{Reset: true, Start: []Sound{{ID: 1, Playing: beep(0, 440)}, {ID: 2, Playing: beep(3, 660)}}})
	b.Present(frame)
	checkHeard(t, heard, "the frame after that")

	b.Pause()
	b.Sounding(nil)
	b.Resume()
	b.Present(frame)
	checkHeard(t, heard, "after a pause with nothing sounding")
	b.Sounding([]Playing{beep(9, 440)})
	b.Present(frame)
	checkHeard(t, heard, "a sound after that", SoundEvent{Start: []Sound{{ID: 3, Playing: beep(9, 440)}}})

	b.Stop()
	b.Sounding(nil)
	b.Present(frame)
	checkHeard(t, heard, "after Stop")
}

// A program that says at each tick that a beep begun at the last even tick
// sounds: the page hears it change at the even ticks. A seek's replay and
// the frame it draws while the program is held tell the page nothing, and
// the first frame after Resume tells it a reset with the beep sounding at
// that tick alone.
func TestBrowser_ASeekSoundsNothingUntilTheProgramGoesOn(t *testing.T) {
	ticks := make(chan time.Time, 1)
	b := newBrowser(newFakeContext(800, 600).value, ticks)
	sounds := make(chan SoundEvent, 64)
	b.OnSounds(func(e SoundEvent) { sounds <- e })
	even := func(n int) []Playing { return []Playing{beep(int64(n-n%2), 440)} }
	shows := make(chan drawn, 64)
	b.Record()
	b.OnShow(func(frame Frame, tick int) { shows <- drawn{tick, int(frame.Steps[0].X), 0} })
	done := make(chan struct{})
	go func() {
		defer close(done)
		for {
			n := 0
			b.Sounding(even(n))
			b.Present(counting(n, 0))
			for {
				if _, open := b.NextInput(); !open {
					break
				}
				n++
				b.Sounding(even(n))
				b.Present(counting(n, 0))
			}
			if !b.Ended() {
				return
			}
		}
	}()
	hear := func(what string, want SoundEvent) {
		t.Helper()
		select {
		case e := <-sounds:
			if !reflect.DeepEqual(e, want) {
				t.Fatalf("%s: the page heard %+v, want %+v", what, e, want)
			}
		case <-time.After(5 * time.Second):
			t.Fatalf("%s: the page heard nothing", what)
		}
	}
	quiet := func(what string) {
		t.Helper()
		select {
		case e := <-sounds:
			t.Fatalf("%s: the page heard %+v", what, e)
		default:
		}
	}
	see(t, shows)
	hear("tick 0", SoundEvent{Start: []Sound{{ID: 1, Playing: beep(0, 440)}}})
	for tick := 1; tick <= 4; tick++ {
		armed(t, b.clock)
		ticks <- fresh()
		see(t, shows)
		if tick%2 == 0 {
			hear("an even tick", SoundEvent{Tick: tick, Stop: []int{tick / 2}, Start: []Sound{{ID: tick/2 + 1, Playing: beep(int64(tick), 440)}}})
		}
		quiet("after the tick")
	}

	b.Seek(1)
	if d := see(t, shows); d.tick != 1 {
		t.Fatalf("a seek back to tick 1 drew %+v", d)
	}
	none(t, shows, "after the seek")
	quiet("a seek back and the frame it draws")
	b.Seek(3)
	if d := see(t, shows); d.tick != 3 {
		t.Fatalf("a seek forward to tick 3 drew %+v", d)
	}
	quiet("a seek forward and the frame it draws")

	b.Resume()
	armed(t, b.clock)
	ticks <- fresh()
	see(t, shows)
	hear("the first frame after Resume", SoundEvent{Tick: 4, Reset: true, Start: []Sound{{ID: 6, Playing: beep(4, 440)}}})
	quiet("after the reset")
	b.Stop()
	<-done
}
