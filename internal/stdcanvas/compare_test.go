package stdcanvas

import (
	"strings"
	"testing"
)

// Compare names the first way a picture differs from its goal: a frame
// that is the goal's steps matches, and each pair below differs in one way
// a reader can see, or in a way no sentence names.
func TestCompare_NamesTheFirstDifference(t *testing.T) {
	const (
		black = "Some(Paint{red: 0, green: 0, blue: 0})"
		green = "Some(Paint{red: 0, green: 128, blue: 0})"
		none  = "None"
	)
	circle := func(r string) string { return "Circle{radius: " + r + ", fill: " + black + ", outline: None}\n" }
	rect := func(w, h, fill string) string {
		return "Rectangle{width: " + w + ", height: " + h + ", fill: " + fill + ", outline: None}\n"
	}
	moved := func(x, y, inner string) string {
		return "Save\nMove{x: " + x + ", y: " + y + "}\n" + inner + "Restore\n"
	}
	stretched := func(w, h, inner string) string {
		return "Save\nScale{wide: " + w + ", tall: " + h + "}\n" + inner + "Restore\n"
	}
	scaled := func(k, inner string) string { return stretched(k, k, inner) }
	faded := func(a, inner string) string { return "Save\nOpacity{amount: " + a + "}\n" + inner + "Restore\n" }
	turned := func(d, inner string) string { return "Save\nTurn{degrees: " + d + "}\n" + inner + "Restore\n" }
	polygon := func(points, fill string) string {
		return "Polygon{points: " + points + ", fill: " + fill + ", outline: None}\n"
	}
	oval := func(w, h, fill string) string {
		return "Oval{width: " + w + ", height: " + h + ", fill: " + fill + ", outline: None}\n"
	}
	curve := func(points, fill string) string {
		return "Curve{points: " + points + ", fill: " + fill + ", outline: None}\n"
	}
	const square = "[(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)]"
	// text is a text step with one of its styling fields written in place
	// of its default.
	text := func(field, value string) string {
		style := map[string]string{"size": "24.0", "face": "Sans", "weight": "Regular", "italic?": "False", "anchor": "Center"}
		style[field] = value
		return `Text{words: "Wave 1", size: ` + style["size"] + ", face: " + style["face"] + ", weight: " + style["weight"] +
			", italic?: " + style["italic?"] + ", anchor: " + style["anchor"] + ", fill: " + black + ", outline: None}\n"
	}
	const (
		stage = "Stage{width: 400, height: 300}\n"
		wide  = "Stage{width: 800, height: 300}\n"
	)
	for _, c := range []struct {
		name, goal, yours string
		same              bool
		want              string
	}{
		{"the same steps", moved("0.0", "-120.0", rect("400.0", "60.0", green)), moved("0.0", "-120.0", rect("400.0", "60.0", green)), true, ""},
		{"a bigger circle", circle("100.0"), circle("30.0"), false, DifferentSize},
		{"a circle half a unit bigger", circle("10.0"), circle("10.5"), false, DifferentSize},
		{"a circle half a unit over", circle("10.0"), moved("0.5", "0.0", circle("10.0")), false, DifferentPlace},
		{"a door on its side", rect("80.0", "160.0", black), rect("160.0", "80.0", black), false, DifferentSize},
		{"grass left black", rect("400.0", "60.0", green), rect("400.0", "60.0", black), false, DifferentColor},
		{"grass left in the middle", moved("0.0", "-120.0", rect("400.0", "60.0", green)), rect("400.0", "60.0", green), false, DifferentPlace},
		{"a circle for a rectangle", rect("40.0", "40.0", black), circle("20.0"), false, DifferentKind},
		{"a shape missing", circle("10.0") + circle("20.0"), circle("10.0"), false, DifferentCount},
		{"two shapes the other way around", circle("10.0") + rect("40.0", "60.0", green), rect("40.0", "60.0", green) + circle("10.0"), false, DifferentOrder},
		{"the same shape twice, in order", circle("10.0") + circle("10.0"), circle("10.0") + circle("10.0"), true, ""},
		{"nothing drawn", circle("10.0"), "", false, DifferentCount},
		{"a second shape moved", circle("10.0") + moved("5.0", "5.0", circle("20.0")), circle("10.0") + circle("20.0"), false, DifferentPlace},
		// Growing after a move doubles the distance from the middle too, so
		// the circle is as big, and in another place.
		{"moved, then grown", moved("50.0", "40.0", scaled("2.0", circle("40.0"))), scaled("2.0", moved("50.0", "40.0", circle("40.0"))), false, DifferentPlace},
		// Drawn the same size by other steps: the steps differ, and no
		// sentence names how.
		{"grown to the same size", scaled("2.0", circle("40.0")), circle("80.0"), false, ""},
		{"grown by a part", scaled("1.5", circle("40.0")), scaled("1.25", circle("40.0")), false, DifferentSize},
		// A stretch grows a shape by the square root of how much it grows
		// its area. A mirror, or a stretch that keeps the area, is no
		// sentence's difference, as a turn is not.
		{"stretched wider", stretched("2.0", "1.0", circle("10.0")), circle("10.0"), false, DifferentSize},
		{"stretched as much as grown", stretched("4.0", "1.0", circle("10.0")), circle("20.0"), false, ""},
		{"mirrored", stretched("-1.0", "1.0", rect("10.0", "20.0", black)), rect("10.0", "20.0", black), false, ""},
		{"mirrored after a move", stretched("-1.0", "1.0", moved("10.0", "0.0", circle("10.0"))), moved("10.0", "0.0", circle("10.0")), false, DifferentPlace},
		{"turned", "Save\nTurn{degrees: 45.0}\n" + rect("10.0", "20.0", black) + "Restore\n", rect("10.0", "20.0", black), false, ""},
		{"faded", faded("0.5", circle("10.0")), circle("10.0"), false, DifferentColor},
		// An opacity replaces the one before, so a fade inside a fade is as
		// faded as one step to the same opacity.
		{"faded in two steps", faded("0.25", circle("10.0")), faded("0.5", faded("0.25", circle("10.0"))), false, ""},
		// A polygon is sized by the box around its points and placed by its
		// first point.
		{"the same polygon", polygon("[(0.0, 0.0), (40.0, 0.0), (0.0, 30.0)]", green), polygon("[(0.0, 0.0), (40.0, 0.0), (0.0, 30.0)]", green), true, ""},
		{"a polygon for a rectangle", rect("40.0", "30.0", green), polygon("[(0.0, 0.0), (40.0, 0.0), (0.0, 30.0)]", green), false, DifferentKind},
		{"a taller polygon", polygon("[(0.0, 0.0), (40.0, 0.0), (0.0, 30.0)]", green), polygon("[(0.0, 0.0), (40.0, 0.0), (0.0, 60.0)]", green), false, DifferentSize},
		{"a polygon left black", polygon("[(0.0, 0.0), (40.0, 0.0), (0.0, 30.0)]", green), polygon("[(0.0, 0.0), (40.0, 0.0), (0.0, 30.0)]", black), false, DifferentColor},
		{"a polygon drawn from elsewhere", polygon("[(10.0, 10.0), (50.0, 10.0), (10.0, 40.0)]", green), polygon("[(0.0, 0.0), (40.0, 0.0), (0.0, 30.0)]", green), false, DifferentPlace},
		{"a polygon moved to its place", polygon("[(10.0, 10.0), (50.0, 10.0), (10.0, 40.0)]", green), moved("10.0", "10.0", polygon("[(0.0, 0.0), (40.0, 0.0), (0.0, 30.0)]", green)), false, ""},
		// Turned about the origin, the first point lands elsewhere.
		{"a polygon turned", turned("90.0", polygon("[(10.0, 0.0), (20.0, 0.0), (10.0, 10.0)]", green)), polygon("[(10.0, 0.0), (20.0, 0.0), (10.0, 10.0)]", green), false, DifferentPlace},
		{"the same box, other corners", polygon("[(0.0, 0.0), (40.0, 0.0), (0.0, 30.0)]", green), polygon("[(0.0, 0.0), (40.0, 30.0), (0.0, 30.0)]", green), false, ""},
		// An oval is sized by its width and height.
		{"the same oval", oval("40.0", "20.0", green), oval("40.0", "20.0", green), true, ""},
		{"a circle for an oval", oval("40.0", "40.0", black), circle("20.0"), false, DifferentKind},
		{"a wider oval", oval("40.0", "20.0", green), oval("60.0", "20.0", green), false, DifferentSize},
		{"an oval on its side", oval("40.0", "20.0", green), oval("20.0", "40.0", green), false, DifferentSize},
		{"an oval moved", moved("5.0", "0.0", oval("40.0", "20.0", green)), oval("40.0", "20.0", green), false, DifferentPlace},
		// A curve is sized and placed as a polygon is.
		{"the same curve", curve(square, green), curve(square, green), true, ""},
		{"a polygon for a curve", curve(square, green), polygon(square, green), false, DifferentKind},
		{"a curve with a point moved out", curve(square, green), curve("[(0.0, 0.0), (40.0, 0.0), (40.0, 50.0), (0.0, 30.0)]", green), false, DifferentSize},
		{"a curve with its first point moved", curve(square, green), curve("[(5.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)]", green), false, DifferentPlace},
		{"a curve with a point moved inside", curve(square, green), curve("[(0.0, 0.0), (40.0, 0.0), (30.0, 20.0), (0.0, 30.0)]", green), false, ""},
		{"a curve moved", curve(square, green), moved("0.0", "5.0", curve(square, green)), false, DifferentPlace},
		// A shape with nothing inside is another color than a filled one.
		{"a ring for a disc", circle("10.0"), "Circle{radius: 10.0, fill: None, outline: None}\n", false, DifferentColor},
		{"an empty oval", oval("40.0", "20.0", none), oval("40.0", "20.0", none), true, ""},
		// Words are sized by their size, and each of their other styling
		// fields has a sentence of its own.
		{"the same words", text("size", "24.0"), text("size", "24.0"), true, ""},
		{"bigger words", text("size", "48.0"), text("size", "24.0"), false, DifferentSize},
		{"words grown to their size", text("size", "48.0"), scaled("2.0", text("size", "24.0")), false, ""},
		{"words in a serif face", text("face", "Serif"), text("face", "Sans"), false, DifferentFace},
		{"bold words", text("weight", "Bold"), text("weight", "Regular"), false, DifferentWeight},
		{"slanted words", text("italic?", "True"), text("italic?", "False"), false, DifferentSlant},
		{"words anchored left", text("anchor", "Left"), text("anchor", "Center"), false, DifferentAnchor},
		{"other words", text("size", "24.0"), strings.Replace(text("size", "24.0"), "Wave 1", "Wave 2", 1), false, ""},
	} {
		goal, err := ParseFrame(stage + c.goal)
		if err != nil {
			t.Fatalf("%s: the goal: %v", c.name, err)
		}
		yours, err := ParseFrame(stage + c.yours)
		if err != nil {
			t.Fatalf("%s: yours: %v", c.name, err)
		}
		same, got := Compare(goal, yours)
		if same != c.same || got != c.want {
			t.Errorf("%s: Compare answers %v, %q; want %v, %q", c.name, same, got, c.same, c.want)
		}
	}
	// The same steps on another stage are another picture, and no sentence
	// says how.
	goal, _ := ParseFrame(stage + circle("10.0"))
	yours, _ := ParseFrame(wide + circle("10.0"))
	if same, got := Compare(goal, yours); same || got != "" {
		t.Errorf("a circle on a wider stage: Compare answers %v, %q; want false, no sentence", same, got)
	}
}

// CompareSeen compares a run's first frame with the goal's, and then, when
// the goal moves, the run's later frame with the goal's: a picture that
// starts right and then differs, or never moves, is named so, and is
// reported as differing later.
func TestCompareSeen_ComparesTheLaterFrameWhenTheGoalMoves(t *testing.T) {
	frame := func(x string) *Frame {
		f, err := ParseFrame("Stage{width: 400, height: 300}\nSave\nMove{x: " + x + ", y: 0.0}\nText{words: \"🌞\", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\nRestore\n")
		if err != nil {
			t.Fatal(err)
		}
		return &f
	}
	turned, err := ParseFrame("Stage{width: 400, height: 300}\nSave\nMove{x: -140.0, y: 0.0}\nTurn{degrees: 90.0}\nText{words: \"🌞\", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\nRestore\n")
	if err != nil {
		t.Fatal(err)
	}
	moves := Seen{First: *frame("-200.0"), Later: frame("-140.0")}
	stands := Seen{First: *frame("-200.0")}
	for _, c := range []struct {
		name        string
		goal, yours Seen
		same        bool
		want        string
		later       bool
	}{
		{"the same moves", moves, moves, true, "", false},
		{"starts elsewhere", moves, Seen{First: *frame("0.0"), Later: frame("-140.0")}, false, DifferentPlace, false},
		{"starts right, then elsewhere", moves, Seen{First: *frame("-200.0"), Later: frame("-170.0")}, false, "It starts right, but a moment later a shape is in a different place.", true},
		{"starts right, then turned", moves, Seen{First: *frame("-200.0"), Later: &turned}, false, "It starts right, but a moment later your picture is not the same.", true},
		{"starts right, and stays there", moves, Seen{First: *frame("-200.0"), Later: frame("-200.0")}, false, "It starts right, but a moment later a shape is in a different place.", true},
		{"starts right, and draws once", moves, stands, false, StopsMoving, true},
		// A goal that stands still is compared by its first frame alone.
		{"a still goal, a moving picture", stands, moves, true, "", false},
		{"a still goal, another picture", stands, Seen{First: *frame("0.0")}, false, DifferentPlace, false},
	} {
		same, got, later := CompareSeen(c.goal, c.yours)
		if same != c.same || got != c.want || later != c.later {
			t.Errorf("%s: CompareSeen answers %v, %q, later %v; want %v, %q, later %v", c.name, same, got, later, c.same, c.want, c.later)
		}
	}
}

// A Watch keeps a run's first frame and the one on the screen when the
// program asks for the input after its tick, and none for a run that asks
// fewer times.
func TestWatch_KeepsTheFirstAndTheLaterFrame(t *testing.T) {
	frame := func(n int64) Frame { return Frame{Stage: Stage{Width: 400, Height: 300 + n}} }
	run := func(ticks, presents int) (Seen, bool) {
		w := NewWatch(NewRecording(make([]Input, ticks)...), 3)
		if presents > 0 {
			w.Present(frame(0))
		}
		for i := 1; i < presents; i++ {
			if _, open := w.NextInput(); !open {
				break
			}
			w.Present(frame(int64(i)))
		}
		if presents > 0 {
			w.NextInput()
		}
		return w.Seen()
	}
	if seen, drew := run(3, 10); !drew || seen.First.Text() != frame(0).Text() || seen.Later == nil || seen.Later.Text() != frame(3).Text() {
		t.Errorf("an animation watched to tick 3: %v %+v; want the first frame and the frame of tick 3", drew, seen)
	}
	if seen, drew := run(1, 10); !drew || seen.Later != nil {
		t.Errorf("a screen that closes at tick 1: %v %+v; want no later frame", drew, seen)
	}
	if seen, drew := run(3, 1); !drew || seen.Later != nil {
		t.Errorf("a picture shown once: %v %+v; want no later frame", drew, seen)
	}
	if seen, drew := run(3, 0); drew || seen.Later != nil || len(seen.First.Steps) != 0 {
		t.Errorf("nothing shown: %v %+v; want nothing", drew, seen)
	}
}

// After Restart a watch keeps the frames of the run that starts again,
// counting its ticks from its start.
func TestWatch_RestartWatchesTheRunThatStartsAgain(t *testing.T) {
	frame := func(n int64) Frame { return Frame{Stage: Stage{Width: 400, Height: 300 + n}} }
	w := NewWatch(NewRecording(make([]Input, 10)...), 2)
	w.Present(frame(50))
	w.NextInput()
	w.Present(frame(51))
	w.Restart()
	if _, drew := w.Seen(); drew {
		t.Fatal("after Restart the watch has still seen a frame")
	}
	w.Present(frame(0))
	for n := int64(1); n <= 3; n++ {
		w.NextInput()
		w.Present(frame(n))
	}
	seen, drew := w.Seen()
	if !drew || seen.First.Text() != frame(0).Text() || seen.Later == nil || seen.Later.Text() != frame(2).Text() {
		t.Errorf("the run that started again: %v %+v; want its first frame and its frame of tick 2", drew, seen)
	}
}

// Compare places and measures a step of every kind, so a kind added to
// Op that it does not know panics here.
func TestCompare_KnowsEveryStep(t *testing.T) {
	frame := Frame{Stage: Stage{Width: 4, Height: 3}}
	for op := OpSave; op.known(); op++ {
		frame.Steps = append(frame.Steps, Step{Op: op})
	}
	for _, s := range shapesOf(frame.Steps) {
		s.sizes()
	}
	if same, _ := Compare(frame, frame); !same {
		t.Errorf("a frame of every step does not match itself")
	}
}

// InStep compares a run's frames with its goal's program's, tick by tick,
// in either order: a match is told once at the last tick compared, a
// difference after it once, a difference before it at its tick, named as
// a start that was right when an earlier tick's frames were the same, and
// nothing is told twice, after a restart drops a frame of another course,
// or after End.
func TestInStep_TellsEachVerdictOnceAtItsTick(t *testing.T) {
	at := func(x int64) Frame {
		return Frame{Stage: Stage{Width: 400, Height: 300}, Steps: []Step{{Op: OpMove, X: float64(x)}, {Op: OpCircle, Radius: 10}}}
	}
	type told struct {
		tick int
		v    Verdict
	}
	// run shows the goal's frame and the run's at each tick from..to, the
	// goal's first at even ticks, and answers what was told.
	run := func(s *InStep, from, to int, goal, yours func(int) Frame) []told {
		var got []told
		for tick := from; tick <= to; tick++ {
			for i, isGoal := range []bool{tick%2 == 0, tick%2 != 0} {
				f := yours(tick)
				if isGoal {
					f = goal(tick)
				}
				s.Shown(isGoal, tick, f)
				if v, ok := s.Verdict(); ok {
					if i == 0 {
						t.Errorf("a verdict was told at tick %d before the second frame of the tick was shown", tick)
					}
					got = append(got, told{tick, v})
				}
			}
		}
		return got
	}
	moving := func(tick int) Frame { return at(int64(tick)) }
	check := func(what string, got []told, want ...told) {
		t.Helper()
		if len(got) != len(want) {
			t.Fatalf("%s: told %+v, want %+v", what, got, want)
		}
		for i := range want {
			if got[i] != want[i] {
				t.Fatalf("%s: told %+v, want %+v", what, got, want)
			}
		}
	}

	s := NewInStep(30)
	check("the same through tick 40", run(s, 0, 40, moving, moving), told{30, Verdict{Matches: true, Tick: 30}})
	stops := func(tick int) Frame { return at(int64(min(tick, 40))) }
	check("a difference after the match", run(s, 41, 50, moving, stops),
		told{41, Verdict{Difference: DifferentPlace, Tick: 41}})
	check("frames after the difference", run(s, 51, 60, moving, moving))
	if !s.End() {
		t.Error("End answers that nothing was told")
	}

	s = NewInStep(30)
	late := func(tick int) Frame { return at(int64(min(tick, 4))) }
	check("a difference at tick 5", run(s, 0, 40, moving, late),
		told{5, Verdict{Difference: StartsRight + "a shape is in a different place.", Tick: 5}})

	s = NewInStep(30)
	check("a difference at the first frames", run(s, 0, 3, moving, func(int) Frame { return at(99) }),
		told{0, Verdict{Difference: DifferentPlace, Tick: 0}})

	// A replay after a seek back shows the ticks compared already: the
	// match is not told again.
	s = NewInStep(30)
	check("the first run", run(s, 0, 35, moving, moving), told{30, Verdict{Matches: true, Tick: 30}})
	s.Restart()
	check("a replay from the start", run(s, 0, 35, moving, moving))

	// A frame of tick 36 the run drew before a seek back waits; the run
	// starts again and draws tick 36 later, in another course, as the goal
	// does: the frame from before is dropped, never compared.
	s = NewInStep(30)
	run(s, 0, 35, moving, moving)
	s.Shown(false, 36, at(-500))
	s.Restart()
	s.Shown(true, 36, at(36))
	s.Shown(false, 36, at(36))
	if v, ok := s.Verdict(); ok {
		t.Errorf("a frame from before a restart was compared: told %+v", v)
	}

	// After End nothing is compared, and End answers that nothing was told.
	s = NewInStep(30)
	run(s, 0, 10, moving, moving)
	if s.End() {
		t.Error("End answers that a verdict was told")
	}
	check("frames after End", run(s, 11, 40, moving, late))
}
