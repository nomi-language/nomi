package stdcanvas

import (
	"math"
	"slices"
)

// Pad is one game controller as the page reads it from the browser, a
// Gamepad: its index, its mapping, its axes, and each button's value and
// whether it is pressed, by the button's place.
type Pad struct {
	Index   int
	Mapping string
	Axes    []float64
	Values  []float64
	Pressed []bool
}

// Controller is std/canvas/host's `Controller`: one controller at one
// tick, as std::canvas's `Controller` holds it, with each stick as its x
// and y and each button as its place in the browser's standard mapping,
// which std::canvas names (package doc, "Controllers").
type Controller struct {
	// Slot is the browser's index for the controller, which stays while it
	// is connected.
	Slot int
	// LeftX, LeftY, RightX and RightY are the sticks, y up, with the dead
	// zone applied (stick).
	LeftX, LeftY, RightX, RightY float64
	// LeftTrigger and RightTrigger are how far each trigger is pressed,
	// from 0 to 1.
	LeftTrigger, RightTrigger float64
	// Buttons is each button held but the triggers, and ButtonsPressed each
	// that went down since the tick before, held now or not, in order.
	Buttons, ButtonsPressed []int
}

// deadZone is how far a stick leans from its center and still reads
// centered.
const deadZone = 0.15

// The standard mapping's places a controller reads by value: axes 0 and 1
// are the left stick, 2 and 3 the right, and buttons 6 and 7 the triggers.
const (
	leftTrigger  = 6
	rightTrigger = 7
)

// stick is a stick as std::canvas's `Stick` holds it, from the browser's
// two axes, x right and y down: y flipped, so up is positive as a
// picture's y is; a lean within deadZone of the center read as the
// center; and the rest rescaled so the dead zone's edge is 0 and full
// tilt 1, never longer than 1. An axis that is not a finite number reads
// 0. It is the one place a stick is read.
func stick(x, y float64) (float64, float64) {
	if math.IsNaN(x) || math.IsInf(x, 0) {
		x = 0
	}
	if math.IsNaN(y) || math.IsInf(y, 0) {
		y = 0
	}
	// 0 - y, not -y, keeps a centered axis +0.
	y = 0 - y
	r := math.Hypot(x, y)
	if r <= deadZone {
		return 0, 0
	}
	scale := min((r-deadZone)/(1-deadZone), 1) / r
	return x * scale, y * scale
}

// controller is p at one tick, with no button pressed.
func (p Pad) controller() Controller {
	axis := func(i int) float64 {
		if i < len(p.Axes) {
			return p.Axes[i]
		}
		return 0
	}
	trigger := func(i int) float64 {
		if i >= len(p.Values) || math.IsNaN(p.Values[i]) {
			return 0
		}
		return min(max(p.Values[i], 0), 1)
	}
	c := Controller{Slot: p.Index, LeftTrigger: trigger(leftTrigger), RightTrigger: trigger(rightTrigger), Buttons: []int{}, ButtonsPressed: []int{}}
	c.LeftX, c.LeftY = stick(axis(0), axis(1))
	c.RightX, c.RightY = stick(axis(2), axis(3))
	for i, down := range p.Pressed {
		if down && i != leftTrigger && i != rightTrigger {
			c.Buttons = append(c.Buttons, i)
		}
	}
	return c
}

// down is whether p's button i is pressed.
func (p Pad) down(i int) bool { return i < len(p.Pressed) && p.Pressed[i] }

// pads is what a display keeps of the controllers (package doc,
// "Controllers"): each the page read last that has the standard mapping,
// in order of index, and each button that went down since the input last
// read them, by the controller's index.
type pads struct {
	now    []Pad
	struck map[int][]int
}

// report takes the controllers the page read now in place of those it
// read before, the ones with the standard mapping alone. A button pressed
// now that was not on the controller of that index before is struck,
// unless quiet, as while the display is paused.
func (p *pads) report(read []Pad, quiet bool) {
	now := make([]Pad, 0, len(read))
	for _, pad := range read {
		if pad.Mapping == "standard" {
			now = append(now, pad)
		}
	}
	slices.SortFunc(now, func(a, b Pad) int { return a.Index - b.Index })
	if !quiet {
		for _, pad := range now {
			i := slices.IndexFunc(p.now, func(before Pad) bool { return before.Index == pad.Index })
			for b := range pad.Pressed {
				if pad.down(b) && (i < 0 || !p.now[i].down(b)) && b != leftTrigger && b != rightTrigger && !slices.Contains(p.struck[pad.Index], b) {
					if p.struck == nil {
						p.struck = map[int][]int{}
					}
					p.struck[pad.Index] = append(p.struck[pad.Index], b)
				}
			}
		}
	}
	p.now = now
}

// read is the controllers at one tick, in order of slot, each with the
// buttons struck since the last read, which it clears. A controller gone
// since takes its presses with it.
func (p *pads) read() []Controller {
	out := make([]Controller, len(p.now))
	for i, pad := range p.now {
		out[i] = pad.controller()
		if struck := p.struck[pad.Index]; len(struck) > 0 {
			out[i].ButtonsPressed = slices.Sorted(slices.Values(struck))
		}
	}
	clear(p.struck)
	return out
}
