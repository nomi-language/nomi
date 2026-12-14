package stdlibadapters

import (
	"context"
	"reflect"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/rt"
)

// TestRtFuncs_CanvasRowsReachTheFramesDisplay holds std/canvas/host's rows
// to what they answer through the generated adapters: `present` hands the
// frame of steps it is given to the display the frame's context carries,
// `sounding` hands it what sounds, each part read from its field, `play`
// hands it one sound's length and voices, read the same way,
// `next_input` answers the display's input, open and field by field, each
// controller as std/canvas/host's `Controller`, and
// then closed, and over a frame with no display each traps with
// stdcanvas.NoDisplay. vmhost's TestDisplay_* run them from Nomi.
func TestRtFuncs_CanvasRowsReachTheFramesDisplay(t *testing.T) {
	table, err := Bind(&hostadapt.Env{})
	if err != nil {
		t.Fatal(err)
	}
	rec := stdcanvas.NewRecording(stdcanvas.Input{Keys: []string{"ArrowLeft", "KeyQ"}, KeysPressed: []string{"KeyQ", "Space"}, PointerX: -5, PointerY: 7.5, PointerPressed: true,
		Controllers: []stdcanvas.Controller{{Slot: 2, LeftX: 0.5, LeftY: -0.25, RightX: 1, RightY: -1, LeftTrigger: 0.125, RightTrigger: 0.75, Buttons: []int{0, 16}, ButtonsPressed: []int{16}}}})
	fr := rt.NewFrame(stdcanvas.WithDisplay(context.Background(), rec))

	frame, want := everyStep()
	if v, err := table["canvas/host.present"](fr, []any{int64(640), int64(360), frame}); err != nil || canonText(v, false) != "Unit" {
		t.Fatalf("present answered %v, %v", v, err)
	}
	if frames := rec.Frames(); len(frames) != 1 || frames[0].Text() != want {
		t.Errorf("the display holds\n%s\nwant one frame\n%s", frameTexts(frames), want)
	}
	// A value that is no Step is refused by name, and nothing is shown.
	notAStep := rtList(rb.Variant("option.Option", "None"))
	if v, err := table["canvas/host.present"](fr, []any{int64(1), int64(1), notAStep}); err == nil || !strings.Contains(err.Error(), "picture.Step") {
		t.Errorf("present of a list of Options answered %v, %v; want a refusal naming picture.Step", v, err)
	}
	if n := len(rec.Frames()); n != 1 {
		t.Errorf("the display holds %d frames after a refused one, want 1", n)
	}
	playing, heard := somePlaying()
	if v, err := table["canvas/host.sounding"](fr, []any{playing}); err != nil || canonText(v, false) != "Unit" {
		t.Fatalf("sounding answered %v, %v", v, err)
	}
	if got := rec.Sounds(); !reflect.DeepEqual(got, heard) {
		t.Errorf("the display heard\n%#v\nwant\n%#v", got, heard)
	}
	voices, played := someVoices()
	if v, err := table["canvas/host.play"](fr, []any{2.75, voices}); err != nil || canonText(v, false) != "Unit" {
		t.Fatalf("play answered %v, %v", v, err)
	}
	if got, ok := rec.Played(); !ok || !reflect.DeepEqual(got, stdcanvas.Played{Seconds: 2.75, Voices: played}) {
		t.Errorf("the display holds\n%#v, %v\nwant the sound of 2.75 seconds of\n%#v", got, ok, played)
	}
	for _, want := range []string{
		`{0=Bool(true), 1=[String("ArrowLeft"), String("KeyQ")], 2=[String("KeyQ"), String("Space")], 3=Float(0xc014000000000000), 4=Float(0x401e000000000000), 5=Bool(false), 6=Bool(true), 7=[canvas/host.Controller/1{buttons=[Int(0), Int(16)], buttons_pressed=[Int(16)], left_trigger=Float(0x3fc0000000000000), left_x=Float(0x3fe0000000000000), left_y=Float(0xbfd0000000000000), right_trigger=Float(0x3fe8000000000000), right_x=Float(0x3ff0000000000000), right_y=Float(0xbff0000000000000), slot=Int(2)}]}`,
		"{0=Bool(false), 1=[], 2=[], 3=Float(0x0), 4=Float(0x0), 5=Bool(false), 6=Bool(false), 7=[]}",
	} {
		v, err := table["canvas/host.next_input"](fr, nil)
		if err != nil {
			t.Fatal(err)
		}
		if got := canonText(v, false); !strings.Contains(got, want) {
			t.Errorf("next_input answered %s, want %q", got, want)
		}
	}

	bare := rt.NewFrame(context.Background())
	for key, args := range map[string][]any{
		"canvas/host.present":    {int64(1), int64(1), rtList()},
		"canvas/host.sounding":   {rtList()},
		"canvas/host.play":       {0.0, rtList()},
		"canvas/host.next_input": nil,
	} {
		func() {
			defer func() {
				e, ok := recover().(*rt.Error)
				if !ok || e.Msg != stdcanvas.NoDisplay {
					t.Errorf("%s with no display stopped with %v, want %q", key, e, stdcanvas.NoDisplay)
				}
			}()
			v, err := table[key](bare, args)
			t.Errorf("%s with no display answered %v, %v", key, v, err)
		}()
	}
}

// everyStep is a frame of every kind of std::picture Step, as a program
// hands one to `present`, and the text of the frame it shows on a stage 640
// by 360. Each kind that is filled and outlined comes once with a fill and
// no outline and once with an outline and no fill; a polygon and a curve
// come with points and with none, and the texts between them take every
// face, weight, slant and anchor, one with a line break. Every number is
// its own, so a field read from another's place fails.
func everyStep() (*rt.List[any], string) {
	n := 0.0
	num := func() float64 { n += 1.25; return n }
	k := int64(0)
	paint := func() *rt.Record {
		k += 3
		return rb.Struct("picture.Paint", "red", k, "green", k+1, "blue", k+2)
	}
	some := func(v any) any { return rb.Variant("option.Option", "Some", v) }
	none := rb.Variant("option.Option", "None")
	outline := func() any {
		return some(rb.Struct("picture.Outline", "color", paint(), "thickness", num()))
	}
	points := func(count int) *rt.List[any] {
		var ps []any
		for range count {
			ps = append(ps, rt.TupleDesc(rt.SlotFloat, rt.SlotFloat).Make(num(), -num()))
		}
		return rtList(ps...)
	}
	step := func(kind string, kv ...any) any { return rb.FieldVariant("picture.Step", kind, kv...) }
	text := func(words, face, weight string, italic bool, anchor string, fill, edge any) any {
		return step("Text", "words", words, "size", num(), "face", rb.Variant("picture.Face", face),
			"weight", rb.Variant("picture.Weight", weight), "italic?", italic,
			"anchor", rb.Variant("picture.Anchor", anchor), "fill", fill, "outline", edge)
	}
	var steps []any
	for _, filled := range []bool{true, false} {
		fill, edge, count := none, none, 0
		styled := func(fill, edge any) any {
			return text(`a "rocket" 🚀`, "Monospace", "Regular", false, "Left", fill, edge)
		}
		if filled {
			fill, count = some(paint()), 3
			styled = func(fill, edge any) any { return text(`a "rocket" 🚀`, "Serif", "Bold", true, "Right", fill, edge) }
		} else {
			edge = outline()
		}
		steps = append(steps,
			step("Circle", "radius", num(), "fill", fill, "outline", edge),
			step("Rectangle", "width", num(), "height", num(), "fill", fill, "outline", edge),
			step("Oval", "width", num(), "height", num(), "fill", fill, "outline", edge),
			styled(fill, edge),
			step("Polygon", "points", points(count), "fill", fill, "outline", edge),
			step("Curve", "points", points(count), "fill", fill, "outline", edge),
		)
	}
	steps = append(steps,
		rb.Variant("picture.Step", "Save"),
		step("Move", "x", num(), "y", -num()),
		step("Turn", "degrees", num()),
		step("Scale", "wide", num(), "tall", num()),
		step("Opacity", "amount", 0.5),
		step("Line", "x", num(), "y", num(), "color", paint(), "thickness", num()),
		text("one\ntwo", "Sans", "Regular", false, "Center", some(paint()), none),
		rb.Variant("picture.Step", "Restore"),
	)
	want := "Stage{width: 640, height: 360}\n" +
		"Circle{radius: 1.25, fill: Some(Paint{red: 3, green: 4, blue: 5}), outline: None}\n" +
		"Rectangle{width: 2.5, height: 3.75, fill: Some(Paint{red: 3, green: 4, blue: 5}), outline: None}\n" +
		"Oval{width: 5.0, height: 6.25, fill: Some(Paint{red: 3, green: 4, blue: 5}), outline: None}\n" +
		"Text{words: \"a \\\"rocket\\\" 🚀\", size: 7.5, face: Serif, weight: Bold, italic?: True, anchor: Right, fill: Some(Paint{red: 3, green: 4, blue: 5}), outline: None}\n" +
		"Polygon{points: [(8.75, -10.0), (11.25, -12.5), (13.75, -15.0)], fill: Some(Paint{red: 3, green: 4, blue: 5}), outline: None}\n" +
		"Curve{points: [(16.25, -17.5), (18.75, -20.0), (21.25, -22.5)], fill: Some(Paint{red: 3, green: 4, blue: 5}), outline: None}\n" +
		"Circle{radius: 25.0, fill: None, outline: Some(Outline{color: Paint{red: 6, green: 7, blue: 8}, thickness: 23.75})}\n" +
		"Rectangle{width: 26.25, height: 27.5, fill: None, outline: Some(Outline{color: Paint{red: 6, green: 7, blue: 8}, thickness: 23.75})}\n" +
		"Oval{width: 28.75, height: 30.0, fill: None, outline: Some(Outline{color: Paint{red: 6, green: 7, blue: 8}, thickness: 23.75})}\n" +
		"Text{words: \"a \\\"rocket\\\" 🚀\", size: 31.25, face: Monospace, weight: Regular, italic?: False, anchor: Left, fill: None, outline: Some(Outline{color: Paint{red: 6, green: 7, blue: 8}, thickness: 23.75})}\n" +
		"Polygon{points: [], fill: None, outline: Some(Outline{color: Paint{red: 6, green: 7, blue: 8}, thickness: 23.75})}\n" +
		"Curve{points: [], fill: None, outline: Some(Outline{color: Paint{red: 6, green: 7, blue: 8}, thickness: 23.75})}\n" +
		"Save\n" +
		"Move{x: 32.5, y: -33.75}\n" +
		"Turn{degrees: 35.0}\n" +
		"Scale{wide: 36.25, tall: 37.5}\n" +
		"Opacity{amount: 0.5}\n" +
		"Line{x: 38.75, y: 40.0, color: Paint{red: 9, green: 10, blue: 11}, thickness: 41.25}\n" +
		"Text{words: \"one\\ntwo\", size: 42.5, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 12, green: 13, blue: 14}), outline: None}\n" +
		"Restore\n"
	return rtList(steps...), want
}

// somePlaying is two sounds as std::canvas hands them to `sounding`, one
// of someVoices and one of no voices, and what the display hears of them.
func somePlaying() (*rt.List[any], []stdcanvas.Playing) {
	voices, heard := someVoices()
	playing := rtList(
		rb.Struct("canvas/host.Playing", "began", int64(7), "voices", voices),
		rb.Struct("canvas/host.Playing", "began", int64(-3), "voices", rtList()),
	)
	return playing, []stdcanvas.Playing{
		{Began: rt.SmallInt(7), Voices: heard},
		{Began: rt.SmallInt(-3), Voices: []stdcanvas.Voice{}},
	}
}

// someVoices is two voices as std::sound hands them to `sounding` and
// `play`, a tone that slides with a loudness curve and noise with none,
// and what the display reads of them. Every number is its own, so a field
// read from another's place fails.
func someVoices() (*rt.List[any], []stdcanvas.Voice) {
	some := func(v any) any { return rb.Variant("option.Option", "Some", v) }
	point := func(at, level float64) any { return rt.TupleDesc(rt.SlotFloat, rt.SlotFloat).Make(at, level) }
	voice := func(start, length float64, source string, hertz float64, slideTo any, volume float64, gains *rt.List[any]) any {
		return rb.Struct("canvas/host.Voice", "start", start, "length", length, "source", source, "hertz", hertz,
			"slide_to", slideTo, "volume", volume, "gains", gains)
	}
	voices := rtList(
		voice(0.5, 0.25, "square", 440, some(880.0), 0.75, rtList(rtList(point(0.5, 0), point(0.625, 1)), rtList())),
		voice(1.5, 2.5, "noise", 0, rb.Variant("option.Option", "None"), 0.125, rtList()),
	)
	slide := 880.0
	return voices, []stdcanvas.Voice{
		{Start: 0.5, Length: 0.25, Source: "square", Hertz: 440, SlideTo: &slide, Volume: 0.75,
			Gains: [][]stdcanvas.Gain{{{At: 0.5, Level: 0}, {At: 0.625, Level: 1}}, {}}},
		{Start: 1.5, Length: 2.5, Source: "noise", Volume: 0.125, Gains: [][]stdcanvas.Gain{}},
	}
}

func frameTexts(frames []stdcanvas.Frame) string {
	var b strings.Builder
	for _, f := range frames {
		b.WriteString(f.Text())
	}
	return b.String()
}
