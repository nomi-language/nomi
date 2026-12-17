package stdcanvas

import (
	"math"
	"reflect"
	"testing"
)

// A stick reads 0, 0 within the dead zone of its center, and past it its
// lean grows from 0 at the dead zone's edge to 1 at full tilt, with y up
// and its length never over 1.
func TestStick_TheDeadZoneAndUp(t *testing.T) {
	past := func(r float64) float64 { return (r - deadZone) / (1 - deadZone) }
	diagonal := math.Sqrt(0.5)
	for _, c := range []struct {
		name         string
		x, y         float64
		wantX, wantY float64
	}{
		{"centered", 0, 0, 0, 0},
		{"just inside the dead zone across", 0.149, 0, 0, 0},
		{"just inside the dead zone down", 0, 0.149, 0, 0},
		{"just inside the dead zone on a diagonal", 0.1, -0.1, 0, 0},
		{"at the dead zone's edge", deadZone, 0, 0, 0},
		{"just outside to the right", 0.16, 0, past(0.16), 0},
		{"just outside to the left", -0.16, 0, -past(0.16), 0},
		{"halfway up, which the browser says is -0.5", 0, -0.5, 0, past(0.5)},
		{"halfway down", 0, 0.5, 0, -past(0.5)},
		{"full tilt right", 1, 0, 1, 0},
		{"full tilt up", 0, -1, 0, 1},
		{"full tilt down and right, on the circle", diagonal, diagonal, diagonal, -diagonal},
		{"into the corner down and right, past the circle", 1, 1, diagonal, -diagonal},
		{"into the corner up and left, past the circle", -0.9, -0.9, -diagonal, diagonal},
		{"an axis that is no number", math.NaN(), math.Inf(1), 0, 0},
	} {
		x, y := stick(c.x, c.y)
		if math.Abs(x-c.wantX) > 1e-12 || math.Abs(y-c.wantY) > 1e-12 {
			t.Errorf("%s: (%v, %v) reads (%v, %v), want (%v, %v)", c.name, c.x, c.y, x, y, c.wantX, c.wantY)
		}
		if length := math.Hypot(x, y); length > 1+1e-12 {
			t.Errorf("%s: (%v, %v) reads a stick %v long", c.name, c.x, c.y, length)
		}
		if math.Signbit(x) && x == 0 || math.Signbit(y) && y == 0 {
			t.Errorf("%s: (%v, %v) reads a negative zero, which a program would print as -0.0", c.name, c.x, c.y)
		}
	}
}

// standardPad is a controller with the standard mapping at index, its
// sticks at axes, and the buttons at down pressed all the way.
func standardPad(index int, axes []float64, down ...int) Pad {
	pad := Pad{Index: index, Mapping: "standard", Axes: axes, Values: make([]float64, 17), Pressed: make([]bool, 17)}
	for _, b := range down {
		pad.Values[b], pad.Pressed[b] = 1, true
	}
	return pad
}

// A standard controller reads its sticks from axes 0 to 3, its triggers
// from the values of buttons 6 and 7, and every other button by whether it
// is pressed, by its place.
func TestPad_AStandardControllerReadsByPlace(t *testing.T) {
	every := make([]int, 17)
	for i := range every {
		every[i] = i
	}
	pad := standardPad(1, []float64{1, 0, 0, -1}, every...)
	pad.Values[6], pad.Values[7] = 0.25, 1.5
	got := pad.controller()
	want := Controller{
		Slot: 1, LeftX: 1, RightY: 1, LeftTrigger: 0.25, RightTrigger: 1,
		Buttons:        []int{0, 1, 2, 3, 4, 5, 8, 9, 10, 11, 12, 13, 14, 15, 16},
		ButtonsPressed: []int{},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("every button down:\n%+v\nwant\n%+v", got, want)
	}

	// Each button alone is its own place; a trigger pressed lightly is held
	// by value and is no button.
	for b := range 17 {
		pad := standardPad(0, nil, b)
		pad.Values[6], pad.Values[7] = 0, 0
		got := pad.controller()
		switch b {
		case leftTrigger, rightTrigger:
			if len(got.Buttons) != 0 {
				t.Errorf("button %d is a trigger and reads as buttons %v", b, got.Buttons)
			}
		default:
			if !reflect.DeepEqual(got.Buttons, []int{b}) {
				t.Errorf("button %d alone reads as buttons %v", b, got.Buttons)
			}
		}
	}

	// A controller with fewer axes and buttons than the mapping names reads
	// the rest as at rest.
	short := Pad{Index: 3, Mapping: "standard", Axes: []float64{0.5}, Values: []float64{1}, Pressed: []bool{true}}
	if got := short.controller(); got.LeftY != 0 || got.RightX != 0 || got.LeftTrigger != 0 || !reflect.DeepEqual(got.Buttons, []int{0}) {
		t.Errorf("a short controller: %+v", got)
	}
}

// A button is pressed at the first read after it went down and at no
// other, as a key is; held, it is not pressed again; let go and pressed
// again, it is. A press read late, after the button was let go, is still a
// press. A report while the display is paused (quiet) presses nothing.
func TestPads_AButtonIsPressedAtItsFirstReadAlone(t *testing.T) {
	var p pads
	check := func(what string, buttons, pressed []int) {
		t.Helper()
		got := p.read()
		if len(got) != 1 || !reflect.DeepEqual(got[0].Buttons, buttons) || !reflect.DeepEqual(got[0].ButtonsPressed, pressed) {
			t.Errorf("%s: %+v, want held %v and pressed %v", what, got, buttons, pressed)
		}
	}
	none := []int{}

	p.report([]Pad{standardPad(0, nil, 0, 12)}, false)
	check("South and up on the D-pad down", []int{0, 12}, []int{0, 12})
	check("the two held", []int{0, 12}, none)
	p.report([]Pad{standardPad(0, nil, 0, 12)}, false)
	check("the same read again", []int{0, 12}, none)
	p.report([]Pad{standardPad(0, nil, 12)}, false)
	check("South let go", []int{12}, none)
	p.report([]Pad{standardPad(0, nil, 0, 12)}, false)
	check("South pressed again", []int{0, 12}, []int{0})

	// Down and up between two reads of the input.
	p.report([]Pad{standardPad(0, nil, 9)}, false)
	p.report([]Pad{standardPad(0, nil)}, false)
	check("Start tapped", none, []int{9})

	// A trigger pulled all the way is no button and presses nothing.
	p.report([]Pad{standardPad(0, nil, 6, 7)}, false)
	if got := p.read(); len(got[0].ButtonsPressed) != 0 || got[0].LeftTrigger != 1 || got[0].RightTrigger != 1 {
		t.Errorf("the triggers pulled: %+v", got[0])
	}

	// While paused: held, and pressed by nothing.
	p.report([]Pad{standardPad(0, nil, 3)}, true)
	check("North down while paused", []int{3}, none)
	p.report([]Pad{standardPad(0, nil, 3)}, false)
	check("North held after the pause", []int{3}, none)
}

// Only a controller with the standard mapping is listed, and the
// controllers are in order of slot, the browser's index, which stays when
// one in a lower slot leaves. A controller that leaves takes its press
// with it.
func TestPads_OnlyStandardControllersInStableSlots(t *testing.T) {
	var p pads
	slots := func() []int {
		var out []int
		for _, c := range p.read() {
			out = append(out, c.Slot)
		}
		return out
	}
	unmapped := standardPad(1, nil, 0)
	unmapped.Mapping = ""
	p.report([]Pad{standardPad(2, nil), unmapped, standardPad(0, nil)}, false)
	if got := slots(); !reflect.DeepEqual(got, []int{0, 2}) {
		t.Errorf("controllers 0 and 2 standard, 1 not: slots %v", got)
	}

	// Player 1 unplugs: player 2 is still in slot 2, and a third player
	// joins in slot 3 with the press that made the browser list it.
	p.report([]Pad{standardPad(2, nil), standardPad(3, nil, 0)}, false)
	got := p.read()
	if len(got) != 2 || got[0].Slot != 2 || got[1].Slot != 3 || !reflect.DeepEqual(got[1].ButtonsPressed, []int{0}) {
		t.Errorf("slot 0 unplugged, slot 3 joined with South: %+v", got)
	}

	p.report([]Pad{standardPad(2, nil, 1)}, false)
	p.report(nil, false)
	if got := p.read(); len(got) != 0 {
		t.Errorf("every controller gone: %+v", got)
	}
}
