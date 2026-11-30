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
