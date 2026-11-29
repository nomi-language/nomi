package stdlibadapters

import (
	"context"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/rt"
)

// TestRtFuncs_CanvasRowsReachTheFramesDisplay holds std/canvas/host's rows
// to what they answer through the generated adapters: `present` hands the
// frame its numbers and words spell to the display the frame's context
// carries, `next_input` answers the display's input as nine numbers and
// then none, and over a frame with no display each traps with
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
	rec := stdcanvas.NewRecording(stdcanvas.Input{Left: true, MouseX: -5, Random: 99})
	fr := rt.NewFrame(stdcanvas.WithDisplay(context.Background(), rec))

	// A circle with no outline, then a text step with one.
	codes := ints(7, 10, 1, 2, 3, 0, 0, 0, 0, 0, 10, 4, 5, 6, 1, 7, 8, 9, 2)
	if v, err := table["canvas/host.present"](fr, []any{codes, words("hi")}); err != nil || canonText(v, false) != "Unit" {
		t.Fatalf("present answered %v, %v", v, err)
	}
	want := "Circle{radius: 10, fill: Paint{red: 1, green: 2, blue: 3}, outline: None}\n" +
		"Text{words: \"hi\", fill: Paint{red: 4, green: 5, blue: 6}, outline: Some(Stroke{color: Paint{red: 7, green: 8, blue: 9}, thickness: 2})}\n"
	if frames := rec.Frames(); len(frames) != 1 || frames[0].Text() != want {
		t.Errorf("the display holds %v, want one frame\n%s", frames, want)
	}
	for _, want := range []string{
		"Int(1), Int(0), Int(0), Int(0), Int(0), Int(-5), Int(0), Int(0), Int(99)",
		"",
	} {
		v, err := table["canvas/host.next_input"](fr, nil)
		if err != nil {
			t.Fatal(err)
		}
		if got := canonText(v, false); !strings.Contains(got, want) || (want == "" && strings.Contains(got, "Int(")) {
			t.Errorf("next_input answered %s, want the numbers %q", got, want)
		}
	}

	bare := rt.NewFrame(context.Background())
	for key, args := range map[string][]any{
		"canvas/host.present":    {ints(), words()},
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
