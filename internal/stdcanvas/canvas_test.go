package stdcanvas

import (
	"context"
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
					*v = Paint{Red: rt.SmallInt(n), Green: rt.SmallInt(n + 1), Blue: rt.SmallInt(n + 2)}
				case **Paint:
					if !edged {
						*v = &Paint{Red: rt.SmallInt(n + 2), Green: rt.SmallInt(n), Blue: rt.SmallInt(n + 1)}
					}
				case **Outline:
					if edged {
						*v = &Outline{Color: Paint{Red: rt.SmallInt(1), Green: rt.SmallInt(n), Blue: rt.SmallInt(3)}, Thickness: float64(-n) / 4}
					}
				case *string:
					*v = "a \"rocket\" 🚀\nand a line"
				case *bool:
					*v = edged
				case choice:
					// Each variant in turn, the last of every enum among them.
					*v.tag = uint8(1 + int(n)%(len(v.names)-1))
					if edged {
						*v.tag = uint8(len(v.names) - 1)
					}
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
		"Square{size: 3}":                          `"Square" is no step`,
		"Move{x: 1.0}":                             `want ", " at column 12`,
		"Turn{degrees: ninety}":                    "want a Float at column 15",
		"Scale{wide: 2.0, tall: 2}":                "want a Float at column 24",
		"Circle{radius: 30, fill: ":                "want a Float at column 16",
		"Save{}":                                   "more after the step at column 5",
		"Text{words: rocket, fill: Paint{red":      "want a quoted string at column 13",
		`Text{words: "a", size: 1.0, face: Script`: "want a name of Sans, Serif, Monospace at column 35",
		`Text{words: "a", size: 1.0, face: Sans, weight: Regular, italic?: true`:     "want a name of False, True at column 67",
		"Circle{radius: 1.0, fill: Some(Paint{red: 1}":                               `want ", green: " at column 44`,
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

// std/canvas/host's `sounding` hands what sounds to the display the
// frame's context carries, which a Recording keeps in place of what it
// kept before, and with no display it traps with NoDisplay.
func TestSounding_ReachesARecording(t *testing.T) {
	rec := NewRecording()
	fr := rt.NewFrame(WithDisplay(context.Background(), rec))
	if got := rec.Sounds(); got != nil {
		t.Fatalf("a recording that heard nothing holds %v", got)
	}
	slide := 880.0
	beep := []Playing{{Began: rt.SmallInt(4), Voices: []Voice{{Length: 0.1, Source: "square", Hertz: 440, SlideTo: &slide, Volume: 0.5, Gains: [][]Gain{{{0, 1}, {0.1, 0}}}}}}}
	Sounding(fr, beep)
	if got := rec.Sounds(); !reflect.DeepEqual(got, beep) {
		t.Errorf("the recording holds %#v, want %#v", got, beep)
	}
	Sounding(fr, []Playing{})
	if got := rec.Sounds(); got == nil || len(got) != 0 {
		t.Errorf("after the program said nothing sounds the recording holds %#v, want an empty list", got)
	}
	defer func() {
		if e, ok := recover().(*rt.Error); !ok || e.Msg != NoDisplay {
			t.Errorf("sounding with no display stopped with %v, want %q", e, NoDisplay)
		}
	}()
	Sounding(rt.NewFrame(context.Background()), beep)
	t.Error("sounding with no display returned")
}
