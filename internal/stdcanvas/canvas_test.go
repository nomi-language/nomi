package stdcanvas

import (
	"math"
	"reflect"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/rt"
)

// A frame's text reads back as the frame: its stage, and a step of every
// kind, each field set to a value of its own, with and without an
// outline, so a kind or a field Step.Text writes and ParseFrame does not
// read fails.
func TestParseFrame_ReadsBackTheText(t *testing.T) {
	frame := Frame{Stage: Stage{Width: 640, Height: 360}}
	n := int64(-3)
	for op := OpSave; op.known(); op++ {
		for _, edged := range []bool{false, true} {
			s := Step{Op: op}
			for _, f := range fields[op] {
				n += 7
				switch v := f.of(&s).(type) {
				case *int64:
					*v = n
				case *float64:
					*v = float64(n) / 8
				case *Paint:
					*v = Paint{Red: n, Green: n + 1, Blue: n + 2}
				case **Outline:
					if edged {
						*v = &Outline{Color: Paint{Red: 1, Green: n, Blue: 3}, Thickness: -n}
					}
				case *string:
					*v = `a "rocket" 🚀\n`
				case *[]Point:
					if edged {
						*v = []Point{{X: n, Y: -n}, {X: 0, Y: 1}, {X: -2, Y: n}}
					}
				default:
					t.Fatalf("%s's field %s is kept as %T, which Text and ParseFrame do not know", op, f.name, v)
				}
			}
			frame.Steps = append(frame.Steps, s)
		}
	}
	text := frame.Text()
	if first, _, _ := strings.Cut(text, "\n"); first != "Stage{width: 640, height: 360}" {
		t.Errorf("the text's first line is %q, want the stage", first)
	}
	got, err := ParseFrame(text)
	if err != nil {
		t.Fatalf("ParseFrame refuses the frame's own text: %v\n%s", err, text)
	}
	if !reflect.DeepEqual(got, frame) {
		t.Errorf("the text\n%s\nreads back as\n%s", text, got.Text())
	}
	if empty, err := ParseFrame(""); err != nil || !reflect.DeepEqual(empty, Frame{}) {
		t.Errorf("an empty text reads as %v, %v; want the zero frame", empty, err)
	}
	if bare, err := ParseFrame("Stage{width: 1, height: 2}\n"); err != nil || bare.Stage != (Stage{1, 2}) || len(bare.Steps) != 0 {
		t.Errorf("a stage alone reads as %v, %v; want a frame of no steps on that stage", bare, err)
	}
}

// A line that is not a step's text is refused, with where it goes wrong,
// and so is a text whose first line is not a stage.
func TestParseFrame_RefusesWhatIsNoStep(t *testing.T) {
	for line, want := range map[string]string{
		"Square{size: 3}":                         `"Square" is no step`,
		"Move{x: 1}":                              `want ", " at column 10`,
		"Turn{degrees: ninety}":                   "want a number at column 15",
		"Scale{factor: 2}":                        "want a Float at column 15",
		"Save{}":                                  "more after the step at column 5",
		"Text{words: rocket, fill: Paint{red":     "want a quoted string at column 13",
		"Circle{radius: 1, fill: Paint{red: 1}":   `want ", green: " at column 37`,
		"Polygon{points: [(1, 2) (3, 4)], fill: ": `want ", " at column 24`,
		"Polygon{points: (1, 2), fill: ":          `want "[" at column 17`,
	} {
		_, err := ParseFrame("Stage{width: 4, height: 3}\n" + line + "\n")
		if err == nil {
			t.Errorf("ParseFrame reads %q", line)
			continue
		}
		if !strings.HasPrefix(err.Error(), "line 2: ") || !strings.Contains(err.Error(), want) {
			t.Errorf("ParseFrame refuses %q with %q, want line 2 and %q", line, err, want)
		}
	}
	for text, want := range map[string]string{
		"Save\n":                         `line 1: want "Stage{width: " at column 1`,
		"Stage{width: 4}\n":              `line 1: want ", height: " at column 15`,
		"Stage{width: 4, height: 3} x\n": "line 1: more after the stage at column 27",
	} {
		if _, err := ParseFrame(text); err == nil || err.Error() != want {
			t.Errorf("ParseFrame(%q) answers %v, want %q", text, err, want)
		}
	}
}

// A polygon's points cross as their count and then each x and y, and a
// count past the numbers that follow it is refused.
func TestReadSteps_APolygonCrossesAsItsCountAndPoints(t *testing.T) {
	ints := func(ns ...int64) *rt.List[rt.Int] { return rt.ListFromGo(ns, rt.SmallInt) }
	steps, err := readSteps(ints(11, 3, 1, 2, -3, 4, 5, -6, 9, 8, 7, 1, 1, 2, 3, 4, 2, 1), nil)
	if err != nil {
		t.Fatal(err)
	}
	want := []Step{
		{Op: OpPolygon, Points: []Point{{1, 2}, {-3, 4}, {5, -6}}, Fill: Paint{9, 8, 7}, Outline: &Outline{Color: Paint{1, 2, 3}, Thickness: 4}},
		{Op: OpRestore},
		{Op: OpSave},
	}
	if !reflect.DeepEqual(steps, want) {
		t.Errorf("read %+v, want %+v", steps, want)
	}
	if _, err := readSteps(ints(11, 4, 1, 2, 3, 4), nil); err == nil || err.Error() != "a polygon of 4 points ends early" {
		t.Errorf("a polygon short of its points: %v", err)
	}
}

// A Scale's factor and an Opacity's amount cross as their IEEE 754 bits, as
// std::canvas's `Float.to_bits` writes them, and arrive as the same Float.
func TestReadSteps_AFloatCrossesAsItsBits(t *testing.T) {
	bits := func(f float64) rt.Int { return rt.SmallInt(int64(math.Float64bits(f))) }
	third, tenth := 1.0/3, 0.1
	codes := rt.ListFromGo([]rt.Int{rt.SmallInt(int64(OpScale)), bits(third), rt.SmallInt(int64(OpOpacity)), bits(tenth)}, func(n rt.Int) rt.Int { return n })
	steps, err := readSteps(codes, nil)
	if err != nil {
		t.Fatal(err)
	}
	want := []Step{{Op: OpScale, Factor: third}, {Op: OpOpacity, Amount: tenth}}
	if !reflect.DeepEqual(steps, want) {
		t.Errorf("read %+v, want %+v", steps, want)
	}
	if got := steps[0].Text(); got != "Scale{factor: 0.3333333333333333}" {
		t.Errorf("the scale reads as %q", got)
	}
}
