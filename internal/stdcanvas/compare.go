package stdcanvas

import (
	"math"
	"strings"
	"sync"
)

// The sentences Compare answers, each naming one way a picture differs
// from the one it should match.
const (
	DifferentCount  = "Your picture has a different number of shapes."
	DifferentOrder  = "Your shapes are right, but in a different order."
	DifferentKind   = "A shape is a different kind of shape."
	DifferentSize   = "A shape is a different size."
	DifferentColor  = "A shape is a different color."
	DifferentPlace  = "A shape is in a different place."
	DifferentFace   = "Some words are in a different kind of font."
	DifferentWeight = "Some words are a different weight."
	DifferentSlant  = "Some words slant differently."
	DifferentAnchor  = "Some words are anchored at a different edge."
)

// Compare answers whether yours is the same stage and steps as goal,
// which is when the two frames' text (Frame.Text) is the same, and when it
// is not, a sentence naming the first way yours differs, or "" when that
// difference is none of the ones the sentences name (package doc,
// "Comparing frames"). Two frames on different stages are different
// pictures, and no sentence names that.
func Compare(goal, yours Frame) (same bool, difference string) {
	if goal.Text() == yours.Text() {
		return true, ""
	}
	if goal.Stage != yours.Stage {
		return false, ""
	}
	want, got := shapesOf(goal.Steps), shapesOf(yours.Steps)
	if len(want) != len(got) {
		return false, DifferentCount
	}
	if reordered(want, got) {
		return false, DifferentOrder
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
		case w.step.Face != g.step.Face:
			return false, DifferentFace
		case w.step.Weight != g.step.Weight:
			return false, DifferentWeight
		case w.step.Italic != g.step.Italic:
			return false, DifferentSlant
		case w.step.Anchor != g.step.Anchor:
			return false, DifferentAnchor
		case w.step.Text() != g.step.Text() || !sameNumbers(w.turn[:], g.turn[:]):
			return false, ""
		}
	}
	return false, ""
}

// The sentences CompareSeen answers for a picture that starts as its goal
// does and then differs from the goal's later frame. StartsRight comes
// before Compare's sentence for the later frame, its first letter lowered,
// or before LaterNotSame when Compare has none.
const (
	StartsRight  = "It starts right, but a moment later "
	LaterNotSame = "your picture is not the same."
	StopsMoving  = "It starts right, but your picture should keep moving, and it stops."
)

// CompareSeen answers whether yours, what a run showed (Watch), matches
// goal: its first frame matches goal's (Compare), and when goal has a
// later frame, yours has one that matches it too. When the first frames
// differ, the sentence is Compare's for them. When only the later ones do,
// it is StartsRight followed by Compare's sentence for them, or StopsMoving
// when yours has no later frame (package doc, "Comparing frames"), and
// later reports that the first frames match and the later ones differ.
func CompareSeen(goal, yours Seen) (same bool, difference string, later bool) {
	if same, difference := Compare(goal.First, yours.First); !same || goal.Later == nil {
		return same, difference, false
	}
	if yours.Later == nil {
		return false, StopsMoving, true
	}
	same, difference = Compare(*goal.Later, *yours.Later)
	if same {
		return true, "", false
	}
	return false, startsRight(difference), true
}

// startsRight is the sentence for a picture that starts as its goal does
// and then differs as Compare's sentence, difference, says: StartsRight,
// then that sentence with its first letter lowered, or LaterNotSame when
// Compare has none.
func startsRight(difference string) string {
	if difference == "" {
		return StartsRight + LaterNotSame
	}
	return StartsRight + strings.ToLower(difference[:1]) + difference[1:]
}

// A Verdict is what a run is told of how it compares with its goal: whether
// it matches, and when it does not, the sentence naming how, or "" when no
// sentence names it, and the tick whose frames it judged.
type Verdict struct {
	Matches    bool
	Difference string
	Tick       int
}

// InStep compares a run with its goal's program running beside it, the
// two in step on one clock (package doc, "Comparing frames"): the frame
// each shows at a tick with the other's at that tick, by Compare, for
// every tick both show. It keeps only the frame waiting for its pair.
//
// The verdicts it settles, each told once (Verdict), are a difference, at
// the tick of the first frames that differ, or a match, once the frames
// have been the same at every tick compared through ticks, and after a
// match, the first difference. A difference after frames that were the
// same, before a match, is named as CompareSeen names a picture that
// starts right; any other is Compare's sentence. Nothing is told after a
// difference.
type InStep struct {
	ticks int

	mu sync.Mutex
	// waiting is the frame shown last whose pair has not been shown, or
	// nil.
	waiting *tickFrame
	// untold is a verdict settled and not yet told, or nil.
	untold *Verdict
	// agreed is set once the frames of a tick have been the same, matched
	// once a match has been settled, told once a verdict has been told,
	// and over once nothing more is compared.
	agreed, matched, told, over bool
}

// tickFrame is the frame one of the two programs showed at a tick.
type tickFrame struct {
	goal  bool
	tick  int
	frame Frame
}

// NewInStep is an InStep that settles a match at tick ticks.
func NewInStep(ticks int) *InStep { return &InStep{ticks: ticks} }

// Shown takes the frame one of the two programs shows at tick, the goal's
// when goal is set. When the other program's frame of that tick is
// waiting, the two are compared, and else this one waits in its place. A
// program that shows more than one frame at a tick is compared by the
// first.
func (s *InStep) Shown(goal bool, tick int, frame Frame) {
	s.mu.Lock()
	defer s.mu.Unlock()
	w := s.waiting
	switch {
	case s.over || s.untold != nil:
		return
	case w == nil || w.tick != tick:
		s.waiting = &tickFrame{goal: goal, tick: tick, frame: frame}
		return
	case w.goal == goal:
		return
	}
	s.waiting = nil
	want, yours := w.frame, frame
	if goal {
		want, yours = frame, w.frame
	}
	same, difference := Compare(want, yours)
	switch {
	case same && !s.matched && tick >= s.ticks:
		s.matched = true
		s.untold = &Verdict{Matches: true, Tick: tick}
	case same:
		s.agreed = true
	case s.agreed && !s.matched:
		// It started right. A difference at the first frames compared, or
		// after a match, is Compare's sentence alone.
		s.untold = &Verdict{Difference: startsRight(difference), Tick: tick}
	default:
		s.untold = &Verdict{Difference: difference, Tick: tick}
	}
}

// Verdict answers the verdict the frames shown have settled, once: the
// run is told it, and it is not answered again.
func (s *InStep) Verdict() (Verdict, bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.untold == nil {
		return Verdict{}, false
	}
	v := *s.untold
	s.untold = nil
	s.told = true
	if !v.Matches {
		s.over = true
	}
	return v, true
}

// Restart drops the frame waiting, for a program that runs again from its
// start (Browser.Ended): a frame it showed before is of another course of
// the run than the frames that come after.
func (s *InStep) Restart() {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.waiting = nil
}

// End ends the comparison, for a run or its goal's run that has ended:
// nothing more is compared or told. It answers whether the run was told a
// verdict.
func (s *InStep) End() (told bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.over = true
	s.untold = nil
	return s.told
}

// same reports whether two shapes draw the same thing in the same place.
func (w shape) same(g shape) bool {
	return w.step.Text() == g.step.Text() && near(w.x, g.x) && near(w.y, g.y) &&
		near(w.scale, g.scale) && sameNumbers(w.turn[:], g.turn[:]) && near(w.opacity, g.opacity)
}

// reordered reports whether got holds want's shapes, each once, in another
// order: which is drawn on top of which is then the only difference.
func reordered(want, got []shape) bool {
	inOrder := true
	used := make([]bool, len(got))
	for i, w := range want {
		if !w.same(got[i]) {
			inOrder = false
		}
		found := false
		for j, g := range got {
			if !used[j] && w.same(g) {
				used[j], found = true, true
				break
			}
		}
		if !found {
			return false
		}
	}
	return !inOrder
}

// A shape is a step that draws (a Circle, Oval, Rectangle, Line, Text,
// Polygon or Curve), with what the Move, Turn, Scale and Opacity steps
// before it in its Save do to it: where its center (a polygon's or a
// curve's first point) lands on the stage, how much it is grown (the
// square root of how much its area grows, so a stretch by 4 across and 1
// up grows it by 2), how it is turned, mirrored and stretched beyond that
// growth, and how opaque it is.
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
		t.e, t.f = t.a*s.X+t.c*s.Y+t.e, t.b*s.X+t.d*s.Y+t.f
	case OpTurn:
		sin, cos := math.Sincos(s.Degrees * math.Pi / 180)
		t.a, t.b, t.c, t.d = t.a*cos+t.c*sin, t.b*cos+t.d*sin, t.c*cos-t.a*sin, t.d*cos-t.b*sin
	case OpScale:
		t.a, t.b, t.c, t.d = t.a*s.Wide, t.b*s.Wide, t.c*s.Tall, t.d*s.Tall
	case OpOpacity:
		t.opacity = s.Amount
	case OpCircle, OpRectangle, OpLine, OpText, OpPolygon, OpOval, OpCurve:
		return t, false
	default:
		panic("stdcanvas: Compare does not know the step " + s.Op.String())
	}
	return t, true
}

// shapesOf answers the shapes a frame's steps draw, in order.
func shapesOf(f []Step) []shape {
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
			// A polygon or a curve is placed by its first point, any other
			// shape by its center.
			var px, py float64
			if (s.Op == OpPolygon || s.Op == OpCurve) && len(s.Points) > 0 {
				px, py = s.Points[0].X, s.Points[0].Y
			}
			x, y := at.a*px+at.c*py+at.e, at.b*px+at.d*py+at.f
			shapes = append(shapes, shape{step: s, x: x, y: y, scale: scale, turn: turn, opacity: at.opacity})
		}
	}
	return shapes
}

// sizes is how large the shape is drawn: its own measures (a text's, its
// size), and its outline's thickness, each grown by its scale.
func (s shape) sizes() []float64 {
	var own []float64
	switch s.step.Op {
	case OpCircle:
		own = []float64{s.step.Radius}
	case OpRectangle, OpOval:
		own = []float64{s.step.Width, s.step.Height}
	case OpLine:
		own = []float64{math.Hypot(s.step.X, s.step.Y), s.step.Thickness}
	case OpText:
		own = []float64{s.step.Size}
	case OpPolygon, OpCurve:
		own = boundingBox(s.step.Points)
	default:
		panic("stdcanvas: Compare does not know the shape " + s.step.Op.String())
	}
	if s.step.Outline != nil {
		own = append(own, s.step.Outline.Thickness)
	}
	for i := range own {
		own[i] *= s.scale
	}
	return own
}

// colors is the shape's paint as a value to compare: its fill (a line's
// color), nil for nothing inside, whether it has an outline and the
// outline's color, and its opacity.
func (s shape) colors() [4]any {
	var fill any
	if s.step.Fill != nil {
		fill = *s.step.Fill
	}
	if s.step.Op == OpLine {
		fill = s.step.Color
	}
	var edge any
	if s.step.Outline != nil {
		edge = s.step.Outline.Color
	}
	return [4]any{fill, edge != nil, edge, math.Round(s.opacity * 1e6)}
}

// boundingBox is how wide and high the smallest upright rectangle around
// points is.
func boundingBox(points []Point) []float64 {
	if len(points) == 0 {
		return []float64{0, 0}
	}
	lo, hi := points[0], points[0]
	for _, p := range points[1:] {
		lo.X, lo.Y = min(lo.X, p.X), min(lo.Y, p.Y)
		hi.X, hi.Y = max(hi.X, p.X), max(hi.Y, p.Y)
	}
	return []float64{hi.X - lo.X, hi.Y - lo.Y}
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
