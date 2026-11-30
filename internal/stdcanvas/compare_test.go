package stdcanvas

import "testing"

// Compare names the first way a picture differs from its goal: a frame
// that is the goal's steps matches, and each pair below differs in one way
// a reader can see, or in a way no sentence names.
func TestCompare_NamesTheFirstDifference(t *testing.T) {
	const (
		black = "Paint{red: 0, green: 0, blue: 0}"
		green = "Paint{red: 0, green: 128, blue: 0}"
	)
	circle := func(r string) string { return "Circle{radius: " + r + ", fill: " + black + ", outline: None}\n" }
	rect := func(w, h, fill string) string {
		return "Rectangle{width: " + w + ", height: " + h + ", fill: " + fill + ", outline: None}\n"
	}
	moved := func(x, y, inner string) string {
		return "Save\nMove{x: " + x + ", y: " + y + "}\n" + inner + "Restore\n"
	}
	sized := func(p, inner string) string { return "Save\nSize{percent: " + p + "}\n" + inner + "Restore\n" }
	turned := func(d, inner string) string { return "Save\nTurn{degrees: " + d + "}\n" + inner + "Restore\n" }
	polygon := func(points, fill string) string {
		return "Polygon{points: " + points + ", fill: " + fill + ", outline: None}\n"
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
		{"the same steps", moved("0", "-120", rect("400", "60", green)), moved("0", "-120", rect("400", "60", green)), true, ""},
		{"a bigger circle", circle("100"), circle("30"), false, DifferentSize},
		{"a door on its side", rect("80", "160", black), rect("160", "80", black), false, DifferentSize},
		{"grass left black", rect("400", "60", green), rect("400", "60", black), false, DifferentColor},
		{"grass left in the middle", moved("0", "-120", rect("400", "60", green)), rect("400", "60", green), false, DifferentPlace},
		{"a circle for a rectangle", rect("40", "40", black), circle("20"), false, DifferentKind},
		{"a shape missing", circle("10") + circle("20"), circle("10"), false, DifferentCount},
		{"two shapes the other way around", circle("10") + rect("40", "60", green), rect("40", "60", green) + circle("10"), false, DifferentOrder},
		{"the same shape twice, in order", circle("10") + circle("10"), circle("10") + circle("10"), true, ""},
		{"nothing drawn", circle("10"), "", false, DifferentCount},
		{"a second shape moved", circle("10") + moved("5", "5", circle("20")), circle("10") + circle("20"), false, DifferentPlace},
		// Growing after a move doubles the distance from the middle too, so
		// the circle is as big, and in another place.
		{"moved, then grown", moved("50", "40", sized("200", circle("40"))), sized("200", moved("50", "40", circle("40"))), false, DifferentPlace},
		// Drawn the same size by other steps: the steps differ, and no
		// sentence names how.
		{"grown to the same size", sized("200", circle("40")), circle("80"), false, ""},
		{"turned", "Save\nTurn{degrees: 45}\n" + rect("10", "20", black) + "Restore\n", rect("10", "20", black), false, ""},
		{"faded", "Save\nOpacity{percent: 50}\n" + circle("10") + "Restore\n", circle("10"), false, DifferentColor},
		// A polygon is sized by the box around its points and placed by its
		// first point.
		{"the same polygon", polygon("[(0, 0), (40, 0), (0, 30)]", green), polygon("[(0, 0), (40, 0), (0, 30)]", green), true, ""},
		{"a polygon for a rectangle", rect("40", "30", green), polygon("[(0, 0), (40, 0), (0, 30)]", green), false, DifferentKind},
		{"a taller polygon", polygon("[(0, 0), (40, 0), (0, 30)]", green), polygon("[(0, 0), (40, 0), (0, 60)]", green), false, DifferentSize},
		{"a polygon left black", polygon("[(0, 0), (40, 0), (0, 30)]", green), polygon("[(0, 0), (40, 0), (0, 30)]", black), false, DifferentColor},
		{"a polygon drawn from elsewhere", polygon("[(10, 10), (50, 10), (10, 40)]", green), polygon("[(0, 0), (40, 0), (0, 30)]", green), false, DifferentPlace},
		{"a polygon moved to its place", polygon("[(10, 10), (50, 10), (10, 40)]", green), moved("10", "10", polygon("[(0, 0), (40, 0), (0, 30)]", green)), false, ""},
		// Turned about the origin, the first point lands elsewhere.
		{"a polygon turned", turned("90", polygon("[(10, 0), (20, 0), (10, 10)]", green)), polygon("[(10, 0), (20, 0), (10, 10)]", green), false, DifferentPlace},
		{"the same box, other corners", polygon("[(0, 0), (40, 0), (0, 30)]", green), polygon("[(0, 0), (40, 30), (0, 30)]", green), false, ""},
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
	goal, _ := ParseFrame(stage + circle("10"))
	yours, _ := ParseFrame(wide + circle("10"))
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
		f, err := ParseFrame("Stage{width: 400, height: 300}\nSave\nMove{x: " + x + ", y: 0}\nText{words: \"🌞\", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}\nRestore\n")
		if err != nil {
			t.Fatal(err)
		}
		return &f
	}
	turned, err := ParseFrame("Stage{width: 400, height: 300}\nSave\nMove{x: -140, y: 0}\nTurn{degrees: 90}\nText{words: \"🌞\", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}\nRestore\n")
	if err != nil {
		t.Fatal(err)
	}
	moves := Seen{First: *frame("-200"), Later: frame("-140")}
	stands := Seen{First: *frame("-200")}
	for _, c := range []struct {
		name        string
		goal, yours Seen
		same        bool
		want        string
		later       bool
	}{
		{"the same moves", moves, moves, true, "", false},
		{"starts elsewhere", moves, Seen{First: *frame("0"), Later: frame("-140")}, false, DifferentPlace, false},
		{"starts right, then elsewhere", moves, Seen{First: *frame("-200"), Later: frame("-170")}, false, "It starts right, but a moment later a shape is in a different place.", true},
		{"starts right, then turned", moves, Seen{First: *frame("-200"), Later: &turned}, false, "It starts right, but a moment later your picture is not the same.", true},
		{"starts right, and stays there", moves, Seen{First: *frame("-200"), Later: frame("-200")}, false, "It starts right, but a moment later a shape is in a different place.", true},
		{"starts right, and draws once", moves, stands, false, StopsMoving, true},
		// A goal that stands still is compared by its first frame alone.
		{"a still goal, a moving picture", stands, moves, true, "", false},
		{"a still goal, another picture", stands, Seen{First: *frame("0")}, false, DifferentPlace, false},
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
