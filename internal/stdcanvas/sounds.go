package stdcanvas

import (
	"fmt"
	"reflect"
	"strings"

	"github.com/nomi-language/nomi/rt"
)

// Sound is a sound the program says sounds, with the id the display knows
// it by.
type Sound struct {
	ID int
	Playing
}

// sounds is what a display keeps of what the program says sounds: each
// sound sounding now with its id, nil until the program first says what
// sounds, and the id given last. The Browser and
// the Recording both keep one, so the two decide alike which sounds start
// (package doc, "In a browser" and "Recording").
type sounds struct {
	now    []Sound
	lastID int
}

// say takes what the program says sounds now, in place of what sounded
// before, and answers the sounds that started. A playing with the began
// and the voices of one sounding before is that sound, still going, which
// keeps its id; any other starts, with the next id.
func (s *sounds) say(playing []Playing) (started []Sound) {
	now := make([]Sound, 0, len(playing))
	kept := make([]bool, len(s.now))
	for _, p := range playing {
		id := 0
		for i, before := range s.now {
			if !kept[i] && reflect.DeepEqual(before.Playing, p) {
				kept[i], id = true, before.ID
				break
			}
		}
		if id == 0 {
			s.lastID++
			id = s.lastID
			started = append(started, Sound{ID: id, Playing: p})
		}
		now = append(now, Sound{ID: id, Playing: p})
	}
	s.now = now
	return started
}

// Started is a sound a recorded run started: the tick the display was at
// when the program first said it sounds, and the sound.
type Started struct {
	Tick int
	Playing
}

// Text is the started sound on one line, its tick and then the playing as
// Nomi writes std/canvas/host's `Playing` value, in the style of
// Step.Text:
// `tick 10: Playing{began: 10, voices: [Voice{start: 0.0, length: 0.1, source: "sine", hertz: 440.0, slide_to: None, volume: 1.0, gains: []}]}`.
func (s Started) Text() string {
	return fmt.Sprintf("tick %d: %s", s.Tick, s.Playing.Text())
}

// Text is the playing as Nomi writes std/canvas/host's `Playing` value.
func (p Playing) Text() string {
	voices := make([]string, len(p.Voices))
	for i, v := range p.Voices {
		voices[i] = v.Text()
	}
	return fmt.Sprintf("Playing{began: %s, voices: [%s]}", p.Began.String(), strings.Join(voices, ", "))
}

// Text is the voice as Nomi writes std/canvas/host's `Voice` value.
func (v Voice) Text() string {
	slide := "None"
	if v.SlideTo != nil {
		slide = "Some(" + rt.FormatFloat(*v.SlideTo) + ")"
	}
	curves := make([]string, len(v.Gains))
	for i, curve := range v.Gains {
		points := make([]string, len(curve))
		for j, g := range curve {
			points[j] = fmt.Sprintf("(%s, %s)", rt.FormatFloat(g.At), rt.FormatFloat(g.Level))
		}
		curves[i] = "[" + strings.Join(points, ", ") + "]"
	}
	return fmt.Sprintf("Voice{start: %s, length: %s, source: %q, hertz: %s, slide_to: %s, volume: %s, gains: [%s]}",
		rt.FormatFloat(v.Start), rt.FormatFloat(v.Length), v.Source, rt.FormatFloat(v.Hertz), slide, rt.FormatFloat(v.Volume), strings.Join(curves, ", "))
}
