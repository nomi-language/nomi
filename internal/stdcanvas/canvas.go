package stdcanvas

import (
	"context"
	"fmt"
	"math"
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

// Present is std/canvas/host's `present`: the frame on a stage width by
// height that codes and words spell (package doc, "How a frame crosses"),
// handed to the display.
func Present(fr *rt.Frame, width, height rt.Int, codes *rt.List[rt.Int], words *rt.List[string]) rt.Unit {
	d := displayOf(fr)
	steps, err := readSteps(codes, words)
	if err != nil {
		rt.Trap("canvas.show: " + err.Error())
	}
	d.Present(Frame{Stage: Stage{Width: width.Saturated(), Height: height.Saturated()}, Steps: steps})
	return rt.Unit{}
}

// NextInput is std/canvas/host's `next_input`: whether the display is still
// open, and its next input field by field, as std::canvas's `Input`
// declares them.
func NextInput(fr *rt.Frame) (open bool, keys *rt.List[string], pointerX, pointerY float64, pointerDown, pointerPressed bool) {
	in, ok := displayOf(fr).NextInput()
	if !ok {
		return false, nil, 0, 0, false, false
	}
	return true, rt.ListFromGo(in.Keys, func(k string) string { return k }), in.PointerX, in.PointerY, in.PointerDown, in.PointerPressed
}

// Input is std::canvas's `Input`: the keys held and where the pointer is
// at one tick.
type Input struct {
	// Keys is each key held, by its KeyboardEvent.code.
	Keys []string
	// PointerX and PointerY are the pointer's place in stage units, as
	// exactly as the display measures it.
	PointerX, PointerY float64
	// PointerDown is whether its main button is held, and PointerPressed
	// whether it went down since the tick before.
	PointerDown, PointerPressed bool
}

// Stage is std::canvas's `Stage`: how many units wide and high a frame's
// stage is.
type Stage struct{ Width, Height int64 }

// Text is the stage as std::canvas writes the `Stage` value, the first line
// of a frame's text form.
func (s Stage) Text() string {
	return fmt.Sprintf("Stage{width: %d, height: %d}", s.Width, s.Height)
}

// Point is one point of a Polygon or Curve step: std::picture's
// `(Float, Float)`.
type Point struct{ X, Y float64 }

// Paint is std::picture's `Paint`: red, green and blue, each 0 to 255.
type Paint struct{ Red, Green, Blue int64 }

// Outline is std::picture's `Outline`: an edge's color and thickness.
type Outline struct {
	Color     Paint
	Thickness float64
}

// Op is which of std::picture's `Step` variants a Step is. Its value is the
// variant's code as a frame crosses (std/canvas.nomi's `step_codes`).
type Op uint8

const (
	OpSave Op = iota + 1
	OpRestore
	OpMove
	OpTurn
	OpScale
	OpOpacity
	OpCircle
	OpRectangle
	OpLine
	OpText
	OpPolygon
	OpOval
	OpCurve
)

// opNames is each Op's variant name, by code. A code past it names no step.
var opNames = [...]string{
	OpSave: "Save", OpRestore: "Restore", OpMove: "Move", OpTurn: "Turn", OpScale: "Scale",
	OpOpacity: "Opacity", OpCircle: "Circle", OpRectangle: "Rectangle", OpLine: "Line", OpText: "Text",
	OpPolygon: "Polygon", OpOval: "Oval", OpCurve: "Curve",
}

func (o Op) String() string {
	if !o.known() {
		return fmt.Sprintf("Op(%d)", o)
	}
	return opNames[o]
}

// Step is one step of a frame: std::picture's `Step`. Only the fields its
// Op's variant declares are set. Every number but a Paint's is a Float.
type Step struct {
	Op Op
	// X and Y are Move's offset and Line's end.
	X, Y    float64
	Degrees float64
	// Wide and Tall are Scale's: how much it stretches x and y.
	Wide, Tall float64
	// Amount is Opacity's, 0 for unseen to 1 for solid.
	Amount float64
	Radius float64
	// Width and Height are Rectangle's and Oval's.
	Width, Height float64
	// Fill is the inside of every shape but a Line, or nil for nothing
	// inside.
	Fill *Paint
	// Color is Line's.
	Color Paint
	// Outline is the edge of every shape but a Line, or nil for none.
	Outline *Outline
	// Thickness is Line's.
	Thickness float64
	Words     string
	// Points is Polygon's and Curve's points, in order.
	Points []Point
}

// Frame is what one `present` hands a display: the stage and the steps,
// first to last.
type Frame struct {
	Stage Stage
	Steps []Step
}

// readSteps reads a frame's steps back from the numbers and words they
// crossed as.
func readSteps(codes *rt.List[rt.Int], words *rt.List[string]) ([]Step, error) {
	var nums []int64
	for l := codes; l != nil; l = l.Tail {
		nums = append(nums, l.Head.Saturated())
	}
	var texts []string
	for l := words; l != nil; l = l.Tail {
		texts = append(texts, l.Head)
	}
	r := &reader{nums: nums, words: texts}
	var steps []Step
	for r.at < len(r.nums) {
		s, err := r.step()
		if err != nil {
			return nil, err
		}
		steps = append(steps, s)
	}
	if len(r.words) != 0 {
		return nil, fmt.Errorf("%d words with no text step", len(r.words))
	}
	return steps, nil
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

// float reads a Float, which crosses as its IEEE 754 bits.
func (r *reader) float() float64 { return math.Float64frombits(uint64(r.num())) }

func (r *reader) paint() Paint { return Paint{Red: r.num(), Green: r.num(), Blue: r.num()} }

// fill reads a fill: 1 and its color, or 0 and three numbers for none.
func (r *reader) fill() *Paint {
	has, p := r.num(), r.paint()
	if has == 0 {
		return nil
	}
	return &p
}

func (r *reader) outline() *Outline {
	has, edge := r.num(), Outline{Color: r.paint(), Thickness: r.float()}
	if has == 0 {
		return nil
	}
	return &edge
}

// step reads one step: its code, then its fields (fields), as
// std/canvas.nomi's `step_codes` writes them. A Float crosses as its IEEE
// 754 bits (reader.float). A Text step's words come from the frame's
// words.
func (r *reader) step() (Step, error) {
	s := Step{Op: Op(r.num())}
	if !s.Op.known() {
		return s, fmt.Errorf("%d is no step's code", s.Op)
	}
	for _, f := range fields[s.Op] {
		switch v := f.of(&s).(type) {
		case *float64:
			*v = r.float()
		case *Paint:
			*v = r.paint()
		case **Paint:
			*v = r.fill()
		case **Outline:
			*v = r.outline()
		case *string:
			if len(r.words) == 0 {
				return s, fmt.Errorf("a text step has no words")
			}
			*v, r.words = r.words[0], r.words[1:]
		case *[]Point:
			// Their count, then each x and y.
			n := r.num()
			if n < 0 || n > int64(len(r.nums)-r.at)/2 {
				return s, fmt.Errorf("a %s of %d points ends early", strings.ToLower(s.Op.String()), n)
			}
			for range n {
				*v = append(*v, Point{X: r.float(), Y: r.float()})
			}
		}
	}
	return s, r.err
}

// A field is one field of a `Step` variant: its name, and where a Step
// keeps it, as a *float64, a *Paint, a **Paint (nil for no fill), a
// **Outline (nil for no outline), a *string or a *[]Point.
type field struct {
	name string
	of   func(*Step) any
}

// fields is each Op's fields, in the order std::picture's `Step`
// declares them. A frame crosses in that order (reader.step; a Text
// step's words cross apart, in the frame's words), and a step's text form
// names them in that order (Step.Text, ParseFrame).
var fields = [...][]field{
	OpSave:    nil,
	OpRestore: nil,
	OpMove:    {{"x", func(s *Step) any { return &s.X }}, {"y", func(s *Step) any { return &s.Y }}},
	OpTurn:    {{"degrees", func(s *Step) any { return &s.Degrees }}},
	OpScale:   {{"wide", func(s *Step) any { return &s.Wide }}, {"tall", func(s *Step) any { return &s.Tall }}},
	OpOpacity: {{"amount", func(s *Step) any { return &s.Amount }}},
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
	OpPolygon: {
		{"points", func(s *Step) any { return &s.Points }},
		{"fill", func(s *Step) any { return &s.Fill }},
		{"outline", func(s *Step) any { return &s.Outline }},
	},
	OpOval: {
		{"width", func(s *Step) any { return &s.Width }},
		{"height", func(s *Step) any { return &s.Height }},
		{"fill", func(s *Step) any { return &s.Fill }},
		{"outline", func(s *Step) any { return &s.Outline }},
	},
	OpCurve: {
		{"points", func(s *Step) any { return &s.Points }},
		{"fill", func(s *Step) any { return &s.Fill }},
		{"outline", func(s *Step) any { return &s.Outline }},
	},
}

// known reports whether o is a step's code.
func (o Op) known() bool { return o != 0 && int(o) < len(opNames) }

// Text is the step as Nomi writes std::picture's `Step` value:
// `Circle{radius: 60.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}`.
// ParseFrame reads it back.
func (s Step) Text() string {
	if !s.Op.known() || len(fields[s.Op]) == 0 {
		return s.Op.String()
	}
	parts := make([]string, 0, len(fields[s.Op]))
	for _, f := range fields[s.Op] {
		var value string
		switch v := f.of(&s).(type) {
		case *float64:
			value = rt.FormatFloat(*v)
		case *Paint:
			value = paintText(*v)
		case **Paint:
			value = "None"
			if p := *v; p != nil {
				value = "Some(" + paintText(*p) + ")"
			}
		case **Outline:
			value = "None"
			if edge := *v; edge != nil {
				value = fmt.Sprintf("Some(Outline{color: %s, thickness: %s})", paintText(edge.Color), rt.FormatFloat(edge.Thickness))
			}
		case *string:
			value = strconv.Quote(*v)
		case *[]Point:
			corners := make([]string, len(*v))
			for i, p := range *v {
				corners[i] = fmt.Sprintf("(%s, %s)", rt.FormatFloat(p.X), rt.FormatFloat(p.Y))
			}
			value = "[" + strings.Join(corners, ", ") + "]"
		}
		parts = append(parts, f.name+": "+value)
	}
	return fmt.Sprintf("%s{%s}", s.Op, strings.Join(parts, ", "))
}

// paintText is p as Step.Text writes it, and textReader.paint reads it.
func paintText(p Paint) string {
	return fmt.Sprintf("Paint{red: %d, green: %d, blue: %d}", p.Red, p.Green, p.Blue)
}

// Text is the frame's stage on its first line, as Stage.Text writes it,
// then one step per line, each as Step.Text writes it. The zero Frame,
// which no `present` hands a display, is "".
func (f Frame) Text() string {
	if f.Stage == (Stage{}) && len(f.Steps) == 0 {
		return ""
	}
	var b strings.Builder
	b.WriteString(f.Stage.Text())
	b.WriteString("\n")
	for _, s := range f.Steps {
		b.WriteString(s.Text())
		b.WriteString("\n")
	}
	return b.String()
}

// ParseFrame reads a frame back from its text form (Frame.Text): its stage
// on the first line, then one step per line. An empty text is the zero
// Frame.
func ParseFrame(text string) (Frame, error) {
	text = strings.TrimSuffix(text, "\n")
	if text == "" {
		return Frame{}, nil
	}
	lines := strings.Split(text, "\n")
	var frame Frame
	p := &textReader{text: lines[0]}
	frame.Stage = p.stage()
	if p.err == nil && p.at != len(p.text) {
		p.fail("more after the stage")
	}
	if p.err != nil {
		return Frame{}, fmt.Errorf("line 1: %w", p.err)
	}
	for i, line := range lines[1:] {
		s, err := parseStep(line)
		if err != nil {
			return Frame{}, fmt.Errorf("line %d: %w", i+2, err)
		}
		frame.Steps = append(frame.Steps, s)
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
			case *float64:
				*v = p.float()
			case *Paint:
				*v = p.paint()
			case **Paint:
				*v = p.fill()
			case **Outline:
				*v = p.outline()
			case *string:
				*v = p.quoted()
			case *[]Point:
				*v = p.points()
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

// int reads a whole number, with a minus sign before one below zero: a
// Paint's part or a Stage's measure.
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

// float reads a Float as Nomi writes it (rt.FormatFloat): digits with a
// point, a minus sign before one below zero, and an exponent at the
// extremes.
func (p *textReader) float() float64 {
	if p.err != nil {
		return 0
	}
	start := p.at
	for p.at < len(p.text) && strings.IndexByte("0123456789.e-+", p.text[p.at]) >= 0 {
		p.at++
	}
	f, err := strconv.ParseFloat(p.text[start:p.at], 64)
	if err != nil || !strings.Contains(p.text[start:p.at], ".") {
		p.at = start
		p.fail("want a Float")
	}
	return f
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

// stage reads a Stage as Stage.Text writes it.
func (p *textReader) stage() Stage {
	var s Stage
	p.literal("Stage{width: ")
	s.Width = p.int()
	p.literal(", height: ")
	s.Height = p.int()
	p.literal("}")
	return s
}

// fill reads a fill as Step.Text writes it: None, or Some of a Paint.
func (p *textReader) fill() *Paint {
	if p.none() {
		return nil
	}
	p.literal("Some(")
	c := p.paint()
	p.literal(")")
	return &c
}

// none reads None, and reports whether it was there.
func (p *textReader) none() bool {
	if p.err == nil && strings.HasPrefix(p.text[p.at:], "None") {
		p.at += len("None")
		return true
	}
	return false
}

// points reads a polygon's or a curve's points as Step.Text writes them:
// a list of pairs of Floats, `[(1.0, 2.0), (3.0, 4.5)]`.
func (p *textReader) points() []Point {
	var corners []Point
	p.literal("[")
	for p.err == nil && !strings.HasPrefix(p.text[p.at:], "]") {
		if len(corners) > 0 {
			p.literal(", ")
		}
		var c Point
		p.literal("(")
		c.X = p.float()
		p.literal(", ")
		c.Y = p.float()
		p.literal(")")
		corners = append(corners, c)
	}
	p.literal("]")
	return corners
}

// outline reads an outline as Step.Text writes it: None, or Some of an
// Outline.
func (p *textReader) outline() *Outline {
	if p.none() {
		return nil
	}
	var edge Outline
	p.literal("Some(Outline{color: ")
	edge.Color = p.paint()
	p.literal(", thickness: ")
	edge.Thickness = p.float()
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
