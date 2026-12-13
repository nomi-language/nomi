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

// Text is the played sound as the tour records it, a line each: its length,
// `seconds: 0.2`, then each voice as Voice.Text writes it.
func (p Played) Text() string {
	var b strings.Builder
	b.WriteString("seconds: " + rt.FormatFloat(p.Seconds) + "\n")
	for _, v := range p.Voices {
		b.WriteString(v.Text())
		b.WriteString("\n")
	}
	return b.String()
}

// Value is the played sound as a page reads it, a plain object for
// js.ValueOf: {voices, seconds}, its voices as voicesValue writes them.
func (p Played) Value() map[string]any {
	return map[string]any{"voices": voicesValue(p.Voices), "seconds": p.Seconds}
}

// voicesValue is voices as a page reads them, for js.ValueOf: each voice
// {start, length, source, hertz, slideTo, volume, gains}, its times in
// seconds, hertz left out for noise, slideTo null for none, and each gain
// curve a list of [seconds, level]. A SoundEvent's started sounds and a
// Played sound carry their voices so.
func voicesValue(voices []Voice) []any {
	out := make([]any, len(voices))
	for j, v := range voices {
		gains := make([]any, len(v.Gains))
		for k, curve := range v.Gains {
			points := make([]any, len(curve))
			for n, p := range curve {
				points[n] = []any{p.At, p.Level}
			}
			gains[k] = points
		}
		voice := map[string]any{"start": v.Start, "length": v.Length, "source": v.Source, "slideTo": nil, "volume": v.Volume, "gains": gains}
		if v.Source != "noise" {
			voice["hertz"] = v.Hertz
		}
		if v.SlideTo != nil {
			voice["slideTo"] = *v.SlideTo
		}
		out[j] = voice
	}
	return out
}
