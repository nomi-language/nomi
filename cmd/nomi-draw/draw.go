//go:build js && wasm

package main

import (
	"bytes"
	"context"
	"fmt"
	"sync"
	"syscall/js"

	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/stdio"
	"github.com/nomi-language/nomi/vmrunner"
)

// A picture's program runs on its own goroutine, since its main waits for
// each tick (std::canvas's next_input) and a Go function JavaScript calls
// must not block. vmrunner's calls_js.go runs a page's calls the same way.
// draw starts a block's pictures, each a program on its own canvas,
// and returns at once; each run reports to the page through the object it
// was given. The pictures share one clock (stdcanvas.Clock), so their
// programs pass their ticks together: a goal lesson whose goal moves runs
// the goal's program beside the reader's, on the reader's input, and
// compares their frames tick by tick (follow). One block's pictures are
// live at a time: starting them stops the ones before (their screens'
// Stop) and waits for them to return before starting the next.

// liveRun is a block's drawing runs that have started and not all
// returned.
type liveRun struct {
	screens []*stdcanvas.Browser
	done    chan struct{}
}

// live is the drawing runs in progress, or nil. A js/wasm program has one
// thread, and nothing blocks between a read of it and the write after.
var live *liveRun

// pageScreen is the screen a drawing run draws on: a Browser over the
// page's canvas, watched to the tick a goal lesson's recording ends
// (stdcanvas.TourTicks). For a goal lesson it holds the goal, and
// tells the page how the run compares with it (compare). Beside a goal
// that moves it holds the comparison of the two programs' frames, which
// both pictures' frames reach (drawing.judge).
type pageScreen struct {
	*stdcanvas.Watch
	page js.Value
	// out is the run's output, its standard output and standard error,
	// which the screen keeps a tick at a time (NextInput).
	out  *bytes.Buffer
	goal *stdcanvas.Seen // nil when the run has no goal
	// beside compares the run's frames with those of the goal's program
	// beside it, for a goal that moves, or is nil.
	beside *stdcanvas.InStep
	// compared is set once the page has heard how the run compares with a
	// goal that stands still, or how it ended.
	compared bool
}

func (s *pageScreen) Present(frame stdcanvas.Frame) {
	s.Watch.Present(frame)
	s.compare(false)
}

// NextInput answers the program's input for its next tick, and drops the
// output written before it, so the run's output holds what the program
// writes at that tick: the output of tick n is what it writes from the
// answer of its input for tick n, and what it writes before the first
// answer is tick 0's. The page gets it with the tick's frame
// (drawing.shown). A seek's replay answers each tick before the one sought
// at once and draws none of their frames, so each of those ticks' output
// is dropped at the next answer, and the frame of the tick sought goes to
// the page with that tick's output alone. The output done reports is what
// the run's output holds at the end: all of it for a program that passes
// no tick, a still picture, and for one that does its last tick's and
// what it wrote after, so a program that plays for an hour keeps one
// tick's output, not an hour's.
func (s *pageScreen) NextInput() (stdcanvas.Input, bool) {
	in, open := s.Watch.NextInput()
	if open {
		s.out.Reset()
	}
	return in, open
}

// compare tells the page how the run compares with its goal, in a run with
// a goal, as soon as that is known. It is the one place the page hears it
// from.
//
// A goal that stands still is judged by its recorded first frame, once:
// at the run's first frame, or when the run ends (ended), an ending with
// no frame compared as an empty frame.
//
// A goal that moves is judged by its program running beside the run,
// frame by frame (stdcanvas.InStep, which the frames both pictures draw
// reach through shown): a difference when the frames of a tick first
// differ, a match once they have been the same through the recording's
// last tick, and after a match the first difference. A run that ends with
// none of these told is judged as the doctest judges it, by the goal's
// recorded frames (stdcanvas.Judge), an ending with no later frame as a
// picture that stops moving.
func (s *pageScreen) compare(ended bool) {
	if s.goal == nil {
		return
	}
	yours, drew := s.Seen()
	if s.beside != nil {
		if v, tell := s.beside.Verdict(); tell {
			s.page.Call("compared", v.Answer(yours.First))
			return
		}
		if !ended || s.beside.End() {
			return
		}
	} else if s.compared || !ended && !drew {
		return
	}
	s.compared = true
	s.page.Call("compared", stdcanvas.Judge(*s.goal, yours).Answer(yours.First))
}

// shown takes a frame one of the two pictures beside a goal that moves
// drew at tick, the goal's when goal is set, and tells the page what it
// settles (compare).
func (s *pageScreen) shown(goal bool, tick int, frame stdcanvas.Frame) {
	s.beside.Shown(goal, tick, frame)
	s.compare(false)
}

// drawing is one picture of a block that draws: its program's image, the
// files its run starts with, the page's side of its run, its goal, the
// screen it draws on and the screen its program draws on through it. judge
// is the reader's screen when the picture is one of the two beside a goal
// that moves, whose frames it compares, and solution is set for the goal's
// picture of the two.
type drawing struct {
	image    []byte
	files    map[string][]byte
	dir      string
	page     js.Value
	goal     *stdcanvas.Seen
	screen   *stdcanvas.Browser
	ps       *pageScreen
	events   map[string]any
	judge    *pageScreen
	solution bool
}

// draw starts the pictures of a block that draws, args[0], an array of
//
//	{ image, files, dir, context, page, goal?, later? }
//
// each a program and the 2D drawing context it draws on (an
// OffscreenCanvas's, in the worker), on one clock. image, files and dir
// are what the compiler's nomiBuildPicture answers for the program: its
// image, a Uint8Array, and the files its run starts with, each a
// Uint8Array by its path from the block's root, in a file system whose
// working directory is dir under that root (stdio.BlockMemory). It
// answers for each
// picture the functions the page calls with what its reader does:
// key(code, down), pointer(x, y), button(down), letGo(), resize(width,
// height), pause(), resume(), seek(tick) and stop()
// (stdcanvas.Browser.Events), or null for a picture that does not start.
// page is the page's side of a picture's run:
//
//	{ presented(tick, output), sounds?(event), sound?(played), drawn(), done({ output, error }), compared({ frame, matches, difference, tick }) }
//
// presented is called after each frame the program's screen draws, with
// its tick (stdcanvas.Browser.OnShow) and the output the program wrote at
// that tick, "" for none (pageScreen.NextInput). sounds, when the page has
// it, is called at a frame drawn after what the program sounds changed,
// with stdcanvas.SoundEvent.Value's object (stdcanvas.Browser.OnSounds);
// the goal's picture of a goal lesson whose goal moves is never called,
// since the reader hears their own program. sound, when the page has it,
// is called each time the program hands its screen a sound alone
// (std::sound's `play`), at once, with stdcanvas.Played.Value's object,
// { voices, seconds }; such a program draws nothing, and its context may
// be null. drawn is called once its main has
// returned, and done after it with the run's output, its last tick's and
// what it wrote after for a program that passed ticks, and its failure as
// the tour shows one (vmrunner.FormatFailure), "" for none. The page
// hands both to the compiler's nomiPictureEnd, which runs the tests. pause
// holds the program at its next next_input until resume, seek sets its
// time and holds it there, which runs main again for an earlier tick
// (stdcanvas.Browser.Seek, Ended), and stop closes the screen, so the
// program's next_input answers None and its main returns.
//
// goal, when given, is a goal lesson's goal, its solution's first frame as
// text, and later its later frame, or "" for a goal that stands still. A
// goal that moves comes with the solution as a second picture, which has
// no goal. The run calls compared as soon as it knows how it compares
// with the goal (pageScreen.compare): once for a goal that stands still,
// and beside a goal that moves a match and then perhaps a difference. A
// run whose main returns with no error before anything was told is
// compared as it ended, before done.
func draw(this js.Value, args []js.Value) any {
	if len(args) < 1 || args[0].Type() != js.TypeObject {
		return nil
	}
	clock := stdcanvas.NewClock()
	answers := make([]any, args[0].Length())
	var drawings []*drawing
	for i := range answers {
		pic := args[0].Index(i)
		text := func(name string) (string, bool) {
			v := pic.Get(name)
			if v.Type() != js.TypeString {
				return "", false
			}
			return v.String(), true
		}
		d := &drawing{page: pic.Get("page"), image: goBytes(pic.Get("image")), files: map[string][]byte{}}
		d.dir, _ = text("dir")
		if files := pic.Get("files"); files.Type() == js.TypeObject {
			names := js.Global().Get("Object").Call("keys", files)
			for i := 0; i < names.Length(); i++ {
				name := names.Index(i).String()
				d.files[name] = goBytes(files.Get(name))
			}
		}
		if first, ok := text("goal"); ok {
			later, _ := text("later")
			want, err := stdcanvas.ParseGoal(first, later)
			if err != nil {
				d.page.Call("done", map[string]any{"output": "", "error": err.Error()})
				continue
			}
			d.goal = &want
		}
		d.screen = clock.Browser(pic.Get("context"))
		d.screen.Record()
		d.screen.OnShow(d.shown)
		d.ps = &pageScreen{Watch: stdcanvas.NewWatch(d.screen, stdcanvas.TourTicks), page: d.page, out: new(bytes.Buffer), goal: d.goal}
		d.events = d.screen.Events()
		drawings = append(drawings, d)
		answers[i] = d.events
	}
	follow(drawings)
	for _, d := range drawings {
		// The goal's program sounds nothing: the reader hears their own.
		if d.page.Get("sounds").Type() == js.TypeFunction && !d.solution {
			d.screen.OnSounds(func(e stdcanvas.SoundEvent) { d.page.Call("sounds", e.Value()) })
		}
		if d.page.Get("sound").Type() == js.TypeFunction && !d.solution {
			d.screen.OnPlay(func(p stdcanvas.Played) { d.page.Call("sound", p.Value()) })
		}
	}
	run := &liveRun{done: make(chan struct{})}
	for _, d := range drawings {
		run.screens = append(run.screens, d.screen)
	}
	before := live
	live = run
	go func() {
		defer close(run.done)
		if before != nil {
			for _, s := range before.screens {
				s.Stop()
			}
			<-before.done
		}
		var wg sync.WaitGroup
		for _, d := range drawings {
			wg.Add(1)
			go func() {
				defer wg.Done()
				d.run()
			}()
		}
		wg.Wait()
		if live == run {
			live = nil
		}
	}()
	return answers
}

// shown hears that the picture's screen drew frame, the frame of tick: it
// tells the page, with the output the program wrote at that tick
// (pageScreen.NextInput), and beside a goal that moves the comparison.
func (d *drawing) shown(frame stdcanvas.Frame, tick int) {
	d.page.Call("presented", tick, d.ps.out.String())
	if d.judge != nil {
		d.judge.shown(d.solution, tick, frame)
	}
}

// follow gives a goal lesson's pictures one input and one comparison: in a
// run with a goal and a partner picture, the goal's program follows the
// reader's, whose screen the page sends its keys and pointer to
// (stdcanvas.Browser.Follow), from the first tick, and each frame either
// draws goes to the reader's screen's comparison (pageScreen.shown). A run
// with no goal is left as it is.
//
// The frames compared at a tick are of one course of the two runs. Both
// programs answer the same input at each tick, the reader's record of it.
// A seek changes the input only of the ticks after the one it seeks, and
// a program that had drawn a frame past that tick runs again from its
// start: that drops the frame waiting for its pair (InStep.Restart), and
// the replay draws no frame but the tick sought's, whose input is the
// record's. No live tick comes until both programs have been sought and
// resumed, so a frame drawn before a seek, of a tick past it, never meets
// one drawn after. A verdict told is not told again (InStep), so a replay
// of ticks compared before tells nothing.
func follow(drawings []*drawing) {
	var reader *drawing
	for _, d := range drawings {
		if d.goal != nil {
			reader = d
		}
	}
	if reader == nil || len(drawings) < 2 {
		return
	}
	reader.ps.beside = stdcanvas.NewInStep(stdcanvas.TourTicks)
	for _, d := range drawings {
		d.judge = reader.ps
		if d != reader {
			d.solution = true
			d.screen.Follow(reader.screen)
		}
	}
}

// run runs the picture's program on its screen and tells the page how it
// ended. A seek to an earlier tick runs main again
// (stdcanvas.Browser.Ended), on the same files, as a run of the compiler's
// would. Its screen is stopped however the run ends, so it leaves the clock
// and the block's other pictures go on without it, and beside a goal that
// moves nothing more is compared.
func (d *drawing) run() {
	files := stdio.BlockMemory(d.dir, d.files)
	stopped := ""
	for {
		err := d.main(files)
		// Main runs again for a seek back, so it has passed a tick, and
		// its screen dropped what was written before that tick's input
		// (pageScreen.NextInput): all out holds is this main's.
		if d.again() {
			d.ps.out.Reset()
			continue
		}
		if err != nil {
			stopped = vmrunner.FormatFailure(err)
		}
		break
	}
	d.screen.Stop()
	d.page.Call("drawn")
	if stopped == "" {
		d.ps.compare(true)
	}
	if d.judge != nil {
		d.judge.beside.End()
	}
	d.page.Call("done", map[string]any{"output": d.ps.out.String(), "error": stopped})
	// The page drops these with the run, and a later call of one would
	// stop the runtime.
	for _, fn := range d.events {
		fn.(js.Func).Release()
	}
}

// main boots the picture's program and runs its main once, on its screen
// and files, its output and standard error to the run's output, and
// answers how it ended. A panic is the run's failure, with its text.
func (d *drawing) main(files stdio.Backend) (err error) {
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("%v", r)
		}
	}()
	in, err := vmrunner.Boot(d.image, d.ps.out, d.ps.out, nil, nil, vmrunner.WithDisplay(d.ps), vmrunner.WithFiles(files))
	if err != nil {
		return err
	}
	if err := in.Main(context.Background()); err != nil {
		in.Close()
		return err
	}
	return in.Close()
}

// again answers whether main runs again from its start once it has
// returned, as a seek back on its screen asks (stdcanvas.Browser.Ended),
// and readies the screen and the comparison beside a goal that moves for
// it.
func (d *drawing) again() bool {
	if !d.screen.Ended() {
		return false
	}
	d.ps.Restart()
	if d.judge != nil {
		d.judge.beside.Restart()
	}
	return true
}

// goBytes is v, a Uint8Array, as bytes, or nil for anything else.
func goBytes(v js.Value) []byte {
	if v.Type() != js.TypeObject || !v.InstanceOf(js.Global().Get("Uint8Array")) {
		return nil
	}
	out := make([]byte, v.Get("length").Int())
	js.CopyBytesToGo(out, v)
	return out
}

// still draws args[1], a frame's text (stdcanvas.Frame.Text), on args[0], a
// 2D drawing context, as a program's present draws it: the first frame a
// block that draws records, which the page shows until the reader runs it
// on a canvas it shaped to the frame's stage.
// It answers "" or why the text is no frame.
func still(this js.Value, args []js.Value) any {
	if len(args) < 2 {
		return "a context and a frame are required"
	}
	frame, err := stdcanvas.ParseFrame(args[1].String())
	if err != nil {
		return err.Error()
	}
	screen := stdcanvas.NewBrowser(args[0])
	screen.Stop()
	screen.Present(frame)
	return ""
}
