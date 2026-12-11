package stdlibadapters

import (
	"context"
	"math"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/rt"
)

// TestRtFuncs_CanvasRowsReachTheFramesDisplay holds std/canvas/host's rows
// to what they answer through the generated adapters: `present` hands the
// frame its numbers and words spell to the display the frame's context
// carries, `next_input` answers the display's input, open and field by
// field, and then closed, and over a frame with no display each traps with
// stdcanvas.NoDisplay. vmhost's TestDisplay_* run them from Nomi.
func TestRtFuncs_CanvasRowsReachTheFramesDisplay(t *testing.T) {
	table, err := Bind(&hostadapt.Env{})
	if err != nil {
		t.Fatal(err)
	}
	ints := func(ns ...int64) *rt.List[any] {
		return rt.ListFromGo(ns, func(n int64) any { return n })
	}
	words := func(ws ...string) *rt.List[any] {
		return rt.ListFromGo(ws, func(w string) any { return w })
	}
	rec := stdcanvas.NewRecording(stdcanvas.Input{Keys: []string{"ArrowLeft", "KeyQ"}, PointerX: -5, PointerY: 7.5, PointerPressed: true})
	fr := rt.NewFrame(stdcanvas.WithDisplay(context.Background(), rec))

	// A circle with no outline, then a text step with one, on a stage 640
	// by 360. A Float crosses as its bits.
	bits := func(f float64) int64 { return int64(math.Float64bits(f)) }
	codes := ints(7, bits(10), 1, 1, 2, 3, 0, 0, 0, 0, 0, 10, 1, 4, 5, 6, 1, 7, 8, 9, bits(2.5))
	if v, err := table["canvas/host.present"](fr, []any{int64(640), int64(360), codes, words("hi")}); err != nil || canonText(v, false) != "Unit" {
		t.Fatalf("present answered %v, %v", v, err)
	}
	want := "Stage{width: 640, height: 360}\n" +
		"Circle{radius: 10.0, fill: Some(Paint{red: 1, green: 2, blue: 3}), outline: None}\n" +
		"Text{words: \"hi\", fill: Some(Paint{red: 4, green: 5, blue: 6}), outline: Some(Outline{color: Paint{red: 7, green: 8, blue: 9}, thickness: 2.5})}\n"
	if frames := rec.Frames(); len(frames) != 1 || frames[0].Text() != want {
		t.Errorf("the display holds %v, want one frame\n%s", frames, want)
	}
	for _, want := range []string{
		`{0=Bool(true), 1=[String("ArrowLeft"), String("KeyQ")], 2=Float(0xc014000000000000), 3=Float(0x401e000000000000), 4=Bool(false), 5=Bool(true)}`,
		"{0=Bool(false), 1=[], 2=Float(0x0), 3=Float(0x0), 4=Bool(false), 5=Bool(false)}",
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
		"canvas/host.present":    {int64(1), int64(1), ints(), words()},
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
