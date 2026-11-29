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
	if o == 0 || int(o) >= len(opNames) {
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

// step reads one step: its code, then the fields its variant declares, in
// the order std/canvas.nomi's `step_codes` writes them.
func (r *reader) step() (Step, error) {
	s := Step{Op: Op(r.num())}
	switch s.Op {
	case OpSave, OpRestore:
	case OpMove:
		s.X, s.Y = r.num(), r.num()
	case OpTurn:
		s.Degrees = r.num()
	case OpSize, OpOpacity:
		s.Percent = r.num()
	case OpCircle:
		s.Radius, s.Fill, s.Outline = r.num(), r.paint(), r.outline()
	case OpRectangle:
		s.Width, s.Height, s.Fill, s.Outline = r.num(), r.num(), r.paint(), r.outline()
	case OpLine:
		s.X, s.Y, s.Color, s.Thickness = r.num(), r.num(), r.paint(), r.num()
	case OpText:
		s.Fill, s.Outline = r.paint(), r.outline()
		if len(r.words) == 0 {
			return s, fmt.Errorf("a text step has no words")
		}
		s.Words, r.words = r.words[0], r.words[1:]
	default:
		return s, fmt.Errorf("%d is no step's code", s.Op)
	}
	return s, r.err
}

// Text is the step as std::canvas writes the `Draw` value:
// `Circle{radius: 60, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}`.
func (s Step) Text() string {
	paint := func(p Paint) string {
		return fmt.Sprintf("Paint{red: %d, green: %d, blue: %d}", p.Red, p.Green, p.Blue)
	}
	outline := func(o *Stroke) string {
		if o == nil {
			return "None"
		}
		return fmt.Sprintf("Some(Stroke{color: %s, thickness: %d})", paint(o.Color), o.Thickness)
	}
	switch s.Op {
	case OpMove:
		return fmt.Sprintf("Move{x: %d, y: %d}", s.X, s.Y)
	case OpTurn:
		return fmt.Sprintf("Turn{degrees: %d}", s.Degrees)
	case OpSize, OpOpacity:
		return fmt.Sprintf("%s{percent: %d}", s.Op, s.Percent)
	case OpCircle:
		return fmt.Sprintf("Circle{radius: %d, fill: %s, outline: %s}", s.Radius, paint(s.Fill), outline(s.Outline))
	case OpRectangle:
		return fmt.Sprintf("Rectangle{width: %d, height: %d, fill: %s, outline: %s}", s.Width, s.Height, paint(s.Fill), outline(s.Outline))
	case OpLine:
		return fmt.Sprintf("Line{x: %d, y: %d, color: %s, thickness: %d}", s.X, s.Y, paint(s.Color), s.Thickness)
	case OpText:
		return fmt.Sprintf("Text{words: %s, fill: %s, outline: %s}", strconv.Quote(s.Words), paint(s.Fill), outline(s.Outline))
	}
	return s.Op.String()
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
