package stdcanvas

import (
	"reflect"
	"strings"
	"testing"
)

// A frame's text reads back as the frame: a step of every kind, each field
// set to a value of its own, with and without an outline, so a kind or a
// field Step.Text writes and ParseFrame does not read fails.
func TestParseFrame_ReadsBackTheText(t *testing.T) {
	var frame Frame
	n := int64(-3)
	for op := OpSave; op.known(); op++ {
		for _, edged := range []bool{false, true} {
			s := Step{Op: op}
			for _, f := range fields[op] {
				n += 7
				switch v := f.of(&s).(type) {
				case *int64:
					*v = n
				case *Paint:
					*v = Paint{Red: n, Green: n + 1, Blue: n + 2}
				case **Stroke:
					if edged {
						*v = &Stroke{Color: Paint{Red: 1, Green: n, Blue: 3}, Thickness: -n}
					}
				case *string:
					*v = `a "rocket" 🚀\n`
				default:
					t.Fatalf("%s's field %s is kept as %T, which Text and ParseFrame do not know", op, f.name, v)
				}
			}
			frame = append(frame, s)
		}
	}
	text := frame.Text()
	got, err := ParseFrame(text)
	if err != nil {
		t.Fatalf("ParseFrame refuses the frame's own text: %v\n%s", err, text)
	}
	if !reflect.DeepEqual(got, frame) {
		t.Errorf("the text\n%s\nreads back as\n%s", text, got.Text())
	}
	if empty, err := ParseFrame(""); err != nil || len(empty) != 0 {
		t.Errorf("an empty text reads as %v, %v; want a frame of no steps", empty, err)
	}
}

// A line that is not a step's text is refused, with where it goes wrong.
func TestParseFrame_RefusesWhatIsNoStep(t *testing.T) {
	for line, want := range map[string]string{
		"Square{size: 3}":                       `"Square" is no step`,
		"Move{x: 1}":                            `want ", " at column 10`,
		"Turn{degrees: ninety}":                 "want a number at column 15",
		"Save{}":                                "more after the step at column 5",
		"Text{words: rocket, fill: Paint{red":   "want a quoted string at column 13",
		"Circle{radius: 1, fill: Paint{red: 1}": `want ", green: " at column 37`,
	} {
		_, err := ParseFrame("Save\n" + line + "\n")
		if err == nil {
			t.Errorf("ParseFrame reads %q", line)
			continue
		}
		if !strings.HasPrefix(err.Error(), "line 2: ") || !strings.Contains(err.Error(), want) {
			t.Errorf("ParseFrame refuses %q with %q, want line 2 and %q", line, err, want)
		}
	}
}
