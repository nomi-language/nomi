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
	} {
		goal, err := ParseFrame(c.goal)
		if err != nil {
			t.Fatalf("%s: the goal: %v", c.name, err)
		}
		yours, err := ParseFrame(c.yours)
		if err != nil {
			t.Fatalf("%s: yours: %v", c.name, err)
		}
		same, got := Compare(goal, yours)
		if same != c.same || got != c.want {
			t.Errorf("%s: Compare answers %v, %q; want %v, %q", c.name, same, got, c.same, c.want)
		}
	}
}

// Compare places and measures a step of every kind, so a kind added to
// Op that it does not know panics here.
func TestCompare_KnowsEveryStep(t *testing.T) {
	var frame Frame
	for op := OpSave; op.known(); op++ {
		frame = append(frame, Step{Op: op})
	}
	for _, s := range shapesOf(frame) {
		s.sizes()
	}
	if same, _ := Compare(frame, frame); !same {
		t.Errorf("a frame of every step does not match itself")
	}
}
