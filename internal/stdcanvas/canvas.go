package stdcanvas

import (
	"context"
	"fmt"
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/rt"
)

// Display is a screen a program draws on (package doc, "The display").
type Display interface {
	// Present shows frame in place of the one before.
	Present(frame Frame)
	// NextInput waits for the next tick and answers the input then, or
	// false once the display has closed.
	NextInput() (Input, bool)
}

// StageWidth and StageHeight are the stage's size in units:
// std/canvas.nomi's `width` and `height`.
const (
	StageWidth  = 400
	StageHeight = 300
)

// NoDisplay is how a crossing stops a program whose machine has no display.
const NoDisplay = "this program draws, and nothing here can show it"

type displayKey struct{}

// WithDisplay is ctx carrying d, which the crossings running on frames
// built over it draw on.
func WithDisplay(ctx context.Context, d Display) context.Context {
	if d == nil {
		return ctx
	}
	return context.WithValue(ctx, displayKey{}, d)
}

// displayOf is the display fr's machine has, or a trap.
func displayOf(fr *rt.Frame) Display {
	if fr != nil && fr.Context() != nil {
		if d, ok := fr.Context().Value(displayKey{}).(Display); ok {
			return d
		}
	}
	rt.Trap(NoDisplay)
	return nil
}

// Present is std/canvas/host's `present`: the frame codes and words spell
// (package doc, "How a frame crosses"), handed to the display.
func Present(fr *rt.Frame, codes *rt.List[rt.Int], words *rt.List[string]) rt.Unit {
	d := displayOf(fr)
	frame, err := readFrame(codes, words)
	if err != nil {
		rt.Trap("canvas.present: " + err.Error())
	}
	d.Present(frame)
	return rt.Unit{}
}

// NextInput is std/canvas/host's `next_input`: the display's next input as
// nine numbers, or none once it has closed.
func NextInput(fr *rt.Frame) *rt.List[int64] {
	in, ok := displayOf(fr).NextInput()
	if !ok {
		return nil
	}
	held := func(b bool) int64 {
		if b {
			return 1
		}
		return 0
	}
	return rt.ListFromGo([]int64{
		held(in.Left), held(in.Right), held(in.Up), held(in.Down), held(in.Space),
		in.MouseX, in.MouseY, held(in.Clicked), in.Random,
	}, func(n int64) int64 { return n })
}

// Input is std::canvas's `Input`: what is held down and where the mouse is
// at one tick.
type Input struct {
	Left, Right, Up, Down, Space bool
	MouseX, MouseY               int64
	Clicked                      bool
	// Random is a number from 0 to 99, new each tick.
	Random int64
}

// Paint is std::canvas's `Paint`: red, green and blue, each 0 to 255.
type Paint struct{ Red, Green, Blue int64 }

// Stroke is std::canvas's `Stroke`: an edge's colour and thickness.
type Stroke struct {
	Color     Paint
	Thickness int64
}

// Op is which of std::canvas's `Draw` variants a Step is. Its value is the
// variant's code as a frame crosses (std/canvas.nomi's `step_codes`).
type Op uint8

const (
	OpSave Op = iota + 1
	OpRestore
	OpMove
	OpTurn
	OpSize
	OpOpacity
	OpCircle
	OpRectangle
	OpLine
	OpText
)

// opNames is each Op's variant name, by code. A code past it names no step.
var opNames = [...]string{
	OpSave: "Save", OpRestore: "Restore", OpMove: "Move", OpTurn: "Turn", OpSize: "Size",
	OpOpacity: "Opacity", OpCircle: "Circle", OpRectangle: "Rectangle", OpLine: "Line", OpText: "Text",
}

func (o Op) String() string {
	if !o.known() {
		return fmt.Sprintf("Op(%d)", o)
	}
	return opNames[o]
}

// Step is one step of a frame: std::canvas's `Draw`. Only the fields its
// Op's variant declares are set.
type Step struct {
	Op Op
	// X and Y are Move's offset and Line's end.
	X, Y    int64
	Degrees int64
	// Percent is Size's and Opacity's.
	Percent       int64
	Radius        int64
	Width, Height int64
	// Fill is Circle's, Rectangle's and Text's fill, and Color is Line's.
	Fill, Color Paint
	// Outline is Circle's, Rectangle's and Text's edge, or nil for none.
	Outline   *Stroke
	Thickness int64
	Words     string
}

// Frame is the steps one `present` hands a display, first to last.
type Frame []Step

// readFrame reads a frame back from the numbers and words it crossed as.
func readFrame(codes *rt.List[rt.Int], words *rt.List[string]) (Frame, error) {
	var nums []int64
	for l := codes; l != nil; l = l.Tail {
		nums = append(nums, l.Head.Saturated())
	}
	var texts []string
	for l := words; l != nil; l = l.Tail {
		texts = append(texts, l.Head)
	}
	r := &reader{nums: nums, words: texts}
	var frame Frame
	for r.at < len(r.nums) {
		s, err := r.step()
		if err != nil {
			return nil, err
		}
		frame = append(frame, s)
	}
	if len(r.words) != 0 {
		return nil, fmt.Errorf("%d words with no text step", len(r.words))
	}
	return frame, nil
}

// reader walks a frame's numbers and words.
type reader struct {
	nums  []int64
	at    int
	words []string
	err   error
}

func (r *reader) num() int64 {
	if r.at >= len(r.nums) {
		if r.err == nil {
			r.err = fmt.Errorf("a step ends early")
		}
		return 0
	}
	n := r.nums[r.at]
	r.at++
	return n
}

func (r *reader) paint() Paint { return Paint{Red: r.num(), Green: r.num(), Blue: r.num()} }

func (r *reader) outline() *Stroke {
	has, edge := r.num(), Stroke{Color: r.paint(), Thickness: r.num()}
	if has == 0 {
		return nil
	}
	return &edge
}

// step reads one step: its code, then its fields (fields), as
// std/canvas.nomi's `step_codes` writes them. A Text step's words come
// from the frame's words.
func (r *reader) step() (Step, error) {
	s := Step{Op: Op(r.num())}
	if !s.Op.known() {
		return s, fmt.Errorf("%d is no step's code", s.Op)
	}
	for _, f := range fields[s.Op] {
		switch v := f.of(&s).(type) {
		case *int64:
			*v = r.num()
		case *Paint:
			*v = r.paint()
		case **Stroke:
			*v = r.outline()
		case *string:
			if len(r.words) == 0 {
				return s, fmt.Errorf("a text step has no words")
			}
			*v, r.words = r.words[0], r.words[1:]
		}
	}
	return s, r.err
}

// A field is one field of a `Draw` variant: its name, and where a Step
// keeps it, as an *int64, a *Paint, a **Stroke (nil for no outline) or a
// *string.
type field struct {
	name string
	of   func(*Step) any
}

// fields is each Op's fields, in the order std/canvas.nomi's `Draw`
// declares them. A frame crosses in that order (reader.step; a Text
// step's words cross apart, in the frame's words), and a step's text form
// names them in that order (Step.Text, ParseFrame).
var fields = [...][]field{
	OpSave:    nil,
	OpRestore: nil,
	OpMove:    {{"x", func(s *Step) any { return &s.X }}, {"y", func(s *Step) any { return &s.Y }}},
	OpTurn:    {{"degrees", func(s *Step) any { return &s.Degrees }}},
	OpSize:    {{"percent", func(s *Step) any { return &s.Percent }}},
	OpOpacity: {{"percent", func(s *Step) any { return &s.Percent }}},
	OpCircle: {
		{"radius", func(s *Step) any { return &s.Radius }},
		{"fill", func(s *Step) any { return &s.Fill }},
		{"outline", func(s *Step) any { return &s.Outline }},
	},
	OpRectangle: {
		{"width", func(s *Step) any { return &s.Width }},
		{"height", func(s *Step) any { return &s.Height }},
		{"fill", func(s *Step) any { return &s.Fill }},
		{"outline", func(s *Step) any { return &s.Outline }},
	},
	OpLine: {
		{"x", func(s *Step) any { return &s.X }},
		{"y", func(s *Step) any { return &s.Y }},
		{"color", func(s *Step) any { return &s.Color }},
		{"thickness", func(s *Step) any { return &s.Thickness }},
	},
	OpText: {
		{"words", func(s *Step) any { return &s.Words }},
		{"fill", func(s *Step) any { return &s.Fill }},
		{"outline", func(s *Step) any { return &s.Outline }},
	},
}

// known reports whether o is a step's code.
func (o Op) known() bool { return o != 0 && int(o) < len(opNames) }

// Text is the step as std::canvas writes the `Draw` value:
// `Circle{radius: 60, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}`.
// ParseFrame reads it back.
func (s Step) Text() string {
	if !s.Op.known() || len(fields[s.Op]) == 0 {
		return s.Op.String()
	}
	parts := make([]string, 0, len(fields[s.Op]))
	for _, f := range fields[s.Op] {
		var value string
		switch v := f.of(&s).(type) {
		case *int64:
			value = strconv.FormatInt(*v, 10)
		case *Paint:
			value = paintText(*v)
		case **Stroke:
			value = "None"
			if edge := *v; edge != nil {
				value = fmt.Sprintf("Some(Stroke{color: %s, thickness: %d})", paintText(edge.Color), edge.Thickness)
			}
		case *string:
			value = strconv.Quote(*v)
		}
		parts = append(parts, f.name+": "+value)
	}
	return fmt.Sprintf("%s{%s}", s.Op, strings.Join(parts, ", "))
}

// paintText is p as Step.Text writes it, and textReader.paint reads it.
func paintText(p Paint) string {
	return fmt.Sprintf("Paint{red: %d, green: %d, blue: %d}", p.Red, p.Green, p.Blue)
}

// Text is the frame one step per line, each as Step.Text writes it.
func (f Frame) Text() string {
	var b strings.Builder
	for _, s := range f {
		b.WriteString(s.Text())
		b.WriteString("\n")
	}
	return b.String()
}

// ParseFrame reads a frame back from its text form (Frame.Text): one step
// per line. An empty text is a frame of no steps.
func ParseFrame(text string) (Frame, error) {
	text = strings.TrimSuffix(text, "\n")
	if text == "" {
		return nil, nil
	}
	var frame Frame
	for i, line := range strings.Split(text, "\n") {
		s, err := parseStep(line)
		if err != nil {
			return nil, fmt.Errorf("line %d: %w", i+1, err)
		}
		frame = append(frame, s)
	}
	return frame, nil
}

// parseStep reads one step as Step.Text writes it.
func parseStep(line string) (Step, error) {
	p := &textReader{text: line}
	var s Step
	name := p.name()
	for op := OpSave; op.known(); op++ {
		if op.String() == name {
			s.Op = op
		}
	}
	if s.Op == 0 {
		return s, fmt.Errorf("%q is no step", name)
	}
	if fs := fields[s.Op]; len(fs) > 0 {
		p.literal("{")
		for i, f := range fs {
			if i > 0 {
				p.literal(", ")
			}
			p.literal(f.name + ": ")
			switch v := f.of(&s).(type) {
			case *int64:
				*v = p.int()
			case *Paint:
				*v = p.paint()
			case **Stroke:
				*v = p.outline()
			case *string:
				*v = p.quoted()
			}
		}
		p.literal("}")
	}
	if p.err == nil && p.at != len(line) {
		p.fail("more after the step")
	}
	return s, p.err
}

// textReader walks one line of a frame's text form.
type textReader struct {
	text string
	at   int
	err  error
}

func (p *textReader) fail(what string) {
	if p.err == nil {
		p.err = fmt.Errorf("%s at column %d", what, p.at+1)
	}
}

// name reads a step's name, its letters.
func (p *textReader) name() string {
	start := p.at
	for p.at < len(p.text) && ('a' <= p.text[p.at] && p.text[p.at] <= 'z' || 'A' <= p.text[p.at] && p.text[p.at] <= 'Z') {
		p.at++
	}
	return p.text[start:p.at]
}

// literal reads want, or fails.
func (p *textReader) literal(want string) {
	if p.err != nil {
		return
	}
	if !strings.HasPrefix(p.text[p.at:], want) {
		p.fail(fmt.Sprintf("want %q", want))
		return
	}
	p.at += len(want)
}

// int reads a whole number, with a minus sign before one below zero.
func (p *textReader) int() int64 {
	if p.err != nil {
		return 0
	}
	start := p.at
	if p.at < len(p.text) && p.text[p.at] == '-' {
		p.at++
	}
	for p.at < len(p.text) && '0' <= p.text[p.at] && p.text[p.at] <= '9' {
		p.at++
	}
	n, err := strconv.ParseInt(p.text[start:p.at], 10, 64)
	if err != nil {
		p.at = start
		p.fail("want a number")
	}
	return n
}

// paint reads a Paint as paintText writes it.
func (p *textReader) paint() Paint {
	var c Paint
	p.literal("Paint{red: ")
	c.Red = p.int()
	p.literal(", green: ")
	c.Green = p.int()
	p.literal(", blue: ")
	c.Blue = p.int()
	p.literal("}")
	return c
}

// outline reads an outline as Step.Text writes it: None, or Some of a
// Stroke.
func (p *textReader) outline() *Stroke {
	if p.err == nil && strings.HasPrefix(p.text[p.at:], "None") {
		p.at += len("None")
		return nil
	}
	var edge Stroke
	p.literal("Some(Stroke{color: ")
	edge.Color = p.paint()
	p.literal(", thickness: ")
	edge.Thickness = p.int()
	p.literal("})")
	return &edge
}

// quoted reads a string as strconv.Quote writes it.
func (p *textReader) quoted() string {
	if p.err != nil {
		return ""
	}
	q, err := strconv.QuotedPrefix(p.text[p.at:])
	if err != nil {
		p.fail("want a quoted string")
		return ""
	}
	p.at += len(q)
	s, _ := strconv.Unquote(q)
	return s
}
