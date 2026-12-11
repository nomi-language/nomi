package stdcanvas

import (
	"math"
	"reflect"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/rt"
)

// A frame's text reads back as the frame: its stage, and a step of every
// kind, each field set to a value of its own, once with a fill and no
// outline and once with an outline and no fill, so a kind or a field
// Step.Text writes and ParseFrame does not read fails.
func TestParseFrame_ReadsBackTheText(t *testing.T) {
	frame := Frame{Stage: Stage{Width: 640, Height: 360}}
	n := int64(-3)
	for op := OpSave; op.known(); op++ {
		for _, edged := range []bool{false, true} {
			s := Step{Op: op}
			for _, f := range fields[op] {
				n += 7
				switch v := f.of(&s).(type) {
				case *float64:
					*v = float64(n) / 8
				case *Paint:
					*v = Paint{Red: n, Green: n + 1, Blue: n + 2}
				case **Paint:
					if !edged {
						*v = &Paint{Red: n + 2, Green: n, Blue: n + 1}
					}
				case **Outline:
					if edged {
						*v = &Outline{Color: Paint{Red: 1, Green: n, Blue: 3}, Thickness: float64(-n) / 4}
					}
				case *string:
					*v = `a "rocket" 🚀\n`
				case *[]Point:
					if edged {
						*v = []Point{{X: float64(n) / 2, Y: float64(-n)}, {X: 0, Y: 1}, {X: -2, Y: float64(n)}}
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
		"Square{size: 3}":                              `"Square" is no step`,
		"Move{x: 1.0}":                                 `want ", " at column 12`,
		"Turn{degrees: ninety}":                        "want a Float at column 15",
		"Scale{wide: 2.0, tall: 2}":                    "want a Float at column 24",
		"Circle{radius: 30, fill: ":                    "want a Float at column 16",
		"Save{}":                                       "more after the step at column 5",
		"Text{words: rocket, fill: Paint{red":          "want a quoted string at column 13",
		"Circle{radius: 1.0, fill: Some(Paint{red: 1}": `want ", green: " at column 44`,
		"Circle{radius: 1.0, fill: Paint{red: 1, green: 2, blue: 3}, outline: None}": `want "Some(" at column 27`,
		"Polygon{points: [(1.0, 2.0) (3.0, 4.0)], fill: ":                            `want ", " at column 28`,
		"Polygon{points: (1.0, 2.0), fill: ":                                         `want "[" at column 17`,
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

// A polygon's points cross as their count and then each x and y, each a
// Float's bits, and a count past the numbers that follow it is refused.
func TestReadSteps_APolygonCrossesAsItsCountAndPoints(t *testing.T) {
	ints := func(ns ...int64) *rt.List[rt.Int] { return rt.ListFromGo(ns, rt.SmallInt) }
	bits := func(f float64) int64 { return int64(math.Float64bits(f)) }
	steps, err := readSteps(ints(
		11, 3, bits(1), bits(2.5), bits(-3), bits(4), bits(5), bits(-6), 1, 9, 8, 7, 1, 1, 2, 3, bits(4),
		13, 3, bits(1), bits(2.5), bits(-3), bits(4), bits(5), bits(-6), 0, 0, 0, 0, 0, 0, 0, 0, 0,
		2, 1), nil)
	if err != nil {
		t.Fatal(err)
	}
	points := []Point{{1, 2.5}, {-3, 4}, {5, -6}}
	want := []Step{
		{Op: OpPolygon, Points: points, Fill: &Paint{9, 8, 7}, Outline: &Outline{Color: Paint{1, 2, 3}, Thickness: 4}},
		{Op: OpCurve, Points: points},
		{Op: OpRestore},
		{Op: OpSave},
	}
	if !reflect.DeepEqual(steps, want) {
		t.Errorf("read %+v, want %+v", steps, want)
	}
	if _, err := readSteps(ints(11, 4, 1, 2, 3, 4), nil); err == nil || err.Error() != "a polygon of 4 points ends early" {
		t.Errorf("a polygon short of its points: %v", err)
	}
	if _, err := readSteps(ints(13, 2, 1, 2), nil); err == nil || err.Error() != "a curve of 2 points ends early" {
		t.Errorf("a curve short of its points: %v", err)
	}
}

// A Float field crosses as its IEEE 754 bits, as std::canvas's
// `Float.to_bits` writes them, and arrives as the same Float, a negative
// or fractional one too, and its text is the Float as Nomi writes it.
func TestReadSteps_AFloatCrossesAsItsBits(t *testing.T) {
	bits := func(f float64) rt.Int { return rt.SmallInt(int64(math.Float64bits(f))) }
	op := func(o Op) rt.Int { return rt.SmallInt(int64(o)) }
	third, tenth := 1.0/3, 0.1
	codes := rt.ListFromGo([]rt.Int{
		op(OpScale), bits(third), bits(-2),
		op(OpOpacity), bits(tenth),
		op(OpMove), bits(0.5), bits(-20),
		op(OpTurn), bits(22.5),
		op(OpOval), bits(2.5), bits(0.75), rt.SmallInt(1), rt.SmallInt(1), rt.SmallInt(2), rt.SmallInt(3),
		rt.SmallInt(0), rt.SmallInt(0), rt.SmallInt(0), rt.SmallInt(0), rt.SmallInt(0),
	}, func(n rt.Int) rt.Int { return n })
	steps, err := readSteps(codes, nil)
	if err != nil {
		t.Fatal(err)
	}
	want := []Step{
		{Op: OpScale, Wide: third, Tall: -2}, {Op: OpOpacity, Amount: tenth}, {Op: OpMove, X: 0.5, Y: -20}, {Op: OpTurn, Degrees: 22.5},
		{Op: OpOval, Width: 2.5, Height: 0.75, Fill: &Paint{1, 2, 3}},
	}
	if !reflect.DeepEqual(steps, want) {
		t.Errorf("read %+v, want %+v", steps, want)
	}
	for i, text := range []string{
		"Scale{wide: 0.3333333333333333, tall: -2.0}", "Opacity{amount: 0.1}", "Move{x: 0.5, y: -20.0}", "Turn{degrees: 22.5}",
		"Oval{width: 2.5, height: 0.75, fill: Some(Paint{red: 1, green: 2, blue: 3}), outline: None}",
	} {
		if got := steps[i].Text(); got != text {
			t.Errorf("step %d reads as %q, want %q", i, got, text)
		}
	}
}
