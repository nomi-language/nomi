package stdcanvas

import "math"

// The sentences Compare answers, each naming one way a picture differs
// from the one it should match.
const (
	DifferentCount = "Your picture has a different number of shapes."
	DifferentKind  = "A shape is a different kind of shape."
	DifferentSize  = "A shape is a different size."
	DifferentColor = "A shape is a different color."
	DifferentPlace = "A shape is in a different place."
)

// Compare answers whether yours is the same steps as goal, which is when
// the two frames' text (Frame.Text) is the same, and when it is not, a
// sentence naming the first way yours differs, or "" when that difference
// is none of the ones the sentences name (package doc, "Comparing
// frames").
func Compare(goal, yours Frame) (same bool, difference string) {
	if goal.Text() == yours.Text() {
		return true, ""
	}
	want, got := shapesOf(goal), shapesOf(yours)
	if len(want) != len(got) {
		return false, DifferentCount
	}
	for i := range want {
		w, g := want[i], got[i]
		switch {
		case w.step.Op != g.step.Op:
			return false, DifferentKind
		case !sameNumbers(w.sizes(), g.sizes()):
			return false, DifferentSize
		case w.colors() != g.colors():
			return false, DifferentColor
		case !near(w.x, g.x) || !near(w.y, g.y):
			return false, DifferentPlace
		case w.step.Text() != g.step.Text() || !sameNumbers(w.turn[:], g.turn[:]):
			return false, ""
		}
	}
	return false, ""
}

// A shape is a step that draws (a Circle, Rectangle, Line or Text), with
// what the Move, Turn, Size and Opacity steps before it in its Save do to
// it: where its center lands on the stage, how much it is grown, how it
// is turned and how opaque it is.
type shape struct {
	step    Step
	x, y    float64
	scale   float64
	turn    [4]float64
	opacity float64
}

// transform is an affine map of the stage, x' = a·x + c·y + e and
// y' = b·x + d·y + f, and the opacity the steps so far give a shape.
type transform struct {
	a, b, c, d, e, f float64
	opacity          float64
}

// apply follows one step that is neither a shape nor Save or Restore,
// answering false for a shape. It panics on a step it does not know, which
// TestCompare_KnowsEveryStep holds every Op to.
func (t transform) apply(s Step) (transform, bool) {
	switch s.Op {
	case OpMove:
		x, y := float64(s.X), float64(s.Y)
		t.e, t.f = t.a*x+t.c*y+t.e, t.b*x+t.d*y+t.f
	case OpTurn:
		sin, cos := math.Sincos(float64(s.Degrees) * math.Pi / 180)
		t.a, t.b, t.c, t.d = t.a*cos+t.c*sin, t.b*cos+t.d*sin, t.c*cos-t.a*sin, t.d*cos-t.b*sin
	case OpSize:
		k := float64(s.Percent) / 100
		t.a, t.b, t.c, t.d = t.a*k, t.b*k, t.c*k, t.d*k
	case OpOpacity:
		t.opacity *= float64(s.Percent) / 100
	case OpCircle, OpRectangle, OpLine, OpText:
		return t, false
	default:
		panic("stdcanvas: Compare does not know the step " + s.Op.String())
	}
	return t, true
}

// shapesOf answers the shapes a frame draws, in order.
func shapesOf(f Frame) []shape {
	at := transform{a: 1, d: 1, opacity: 1}
	var saved []transform
	var shapes []shape
	for _, s := range f {
		switch s.Op {
		case OpSave:
			saved = append(saved, at)
		case OpRestore:
			if n := len(saved); n > 0 {
				at, saved = saved[n-1], saved[:n-1]
			}
		default:
			next, ok := at.apply(s)
			if ok {
				at = next
				continue
			}
			scale := math.Sqrt(math.Abs(at.a*at.d - at.b*at.c))
			turn := [4]float64{at.a, at.b, at.c, at.d}
			if scale > 0 {
				for i := range turn {
					turn[i] /= scale
				}
			}
			shapes = append(shapes, shape{step: s, x: at.e, y: at.f, scale: scale, turn: turn, opacity: at.opacity})
		}
	}
	return shapes
}

// sizes is how large the shape is drawn: its own measures, and its
// outline's thickness, each grown by its scale.
func (s shape) sizes() []float64 {
	var own []int64
	switch s.step.Op {
	case OpCircle:
		own = []int64{s.step.Radius}
	case OpRectangle:
		own = []int64{s.step.Width, s.step.Height}
	case OpLine:
		own = []int64{int64(math.Round(math.Hypot(float64(s.step.X), float64(s.step.Y)))), s.step.Thickness}
	case OpText:
		own = []int64{1}
	default:
		panic("stdcanvas: Compare does not know the shape " + s.step.Op.String())
	}
	if s.step.Outline != nil {
		own = append(own, s.step.Outline.Thickness)
	}
	sizes := make([]float64, len(own))
	for i, n := range own {
		sizes[i] = float64(n) * s.scale
	}
	return sizes
}

// colors is the shape's paint as a value to compare: its fill (a line's
// color), whether it has an outline and the outline's color, and its
// opacity.
func (s shape) colors() [4]any {
	fill := s.step.Fill
	if s.step.Op == OpLine {
		fill = s.step.Color
	}
	var edge any
	if s.step.Outline != nil {
		edge = s.step.Outline.Color
	}
	return [4]any{fill, edge != nil, edge, math.Round(s.opacity * 1e6)}
}

func sameNumbers(a, b []float64) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if !near(a[i], b[i]) {
			return false
		}
	}
	return true
}

func near(a, b float64) bool { return math.Abs(a-b) < 1e-6 }
