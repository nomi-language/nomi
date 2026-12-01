//go:build js && wasm

package main

import (
	"sync"
	"syscall/js"

	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/tourpackages"
)

// A block that draws runs on its own goroutine, since its main waits for
// each tick (std::canvas's next_input) and a Go function JavaScript calls
// must not block. vmrunner's calls_js.go runs a page's calls the same way.
// nomiDraw starts a block's pictures, each a program on its own canvas,
// and returns at once; each run reports to the page through the object it
// was given. The pictures share one clock (stdcanvas.Clock), so their
// programs pass their ticks together: a goal lesson whose goal moves runs
// the goal's program beside the reader's, on the reader's input once the
// ticks the lesson compares have passed (follow). One block's pictures are
// live at a time: starting them stops the ones before (their screens'
// Stop) and waits for them to return before loading the next.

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
// page's canvas, watched to the tick a goal lesson compares
// (tourpackages.ScreenTicks). For a goal lesson it holds the goal, and
// tells the page once how the run compares with it. Beside a goal that
// moves, its Browser answers nothing held up to that tick (follow), as the
// goal's recording did.
type pageScreen struct {
	*stdcanvas.Watch
	page js.Value
	goal *stdcanvas.Seen // nil when the run has no goal
	// compared is set once the page has heard the comparison.
	compared bool
}

func (s *pageScreen) Present(frame stdcanvas.Frame) {
	s.Watch.Present(frame)
	s.compare(false)
}

func (s *pageScreen) NextInput() (stdcanvas.Input, bool) {
	in, open := s.Watch.NextInput()
	s.compare(false)
	return in, open
}

// compare tells the page how the run compares with the goal, once, in a
// run with a goal, as soon as that is known: at the first frame when it
// differs from the goal's or the goal has no later frame, else once the run has
// shown its later frame, and at the latest when the run ends (ended), an
// ending with no frame compared as an empty frame and one with no later
// frame as a picture that stops moving. A seek that runs the program again
// tells the page nothing more: the watch then watches the run that starts
// again, which shows the same frames at the same ticks.
func (s *pageScreen) compare(ended bool) {
	if s.goal == nil || s.compared {
		return
	}
	yours, drew := s.Seen()
	if !ended {
		if !drew {
			return
		}
		// A first frame that is the goal's waits for the later frame, when
		// the goal has one. CompareSeen cannot say this: it answers a run
		// with no later frame as one that stopped moving.
		if same, _ := stdcanvas.Compare(s.goal.First, yours.First); same && s.goal.Later != nil && yours.Later == nil {
			return
		}
	}
	s.compared = true
	s.page.Call("compared", comparison(*s.goal, yours))
}

// drawing is one picture of a block that draws: its program's source, the
// page's side of its run, its goal, and the screen it draws on.
type drawing struct {
	src    string
	page   js.Value
	goal   *stdcanvas.Seen
	screen *stdcanvas.Browser
	events map[string]any
}

// draw starts the pictures of a block that draws, args[0], an array of
//
//	{ source, context, page, goal?, later? }
//
// each a program and the 2D drawing context it draws on (an
// OffscreenCanvas's, in the worker), on one clock, and answers for each
// picture the functions the page calls with what its reader does:
// key(code, down), pointer(x, y), button(down), letGo(), resize(width,
// height), pause(), resume(), seek(tick) and stop()
// (stdcanvas.Browser.Events), or null for a picture that does not start.
// page is the page's side of a picture's run:
//
//	{ presented(tick), drawn(), done({ output, error, stage }), compared({ frame, matches, difference, tick }) }
//
// presented is called after each frame the program's screen draws, with
// its tick (stdcanvas.Browser.OnShow), drawn once its main has returned
// (its tests run after), and done with what nomiRun answers for the block,
// its tests' report included. pause holds the program at its next
// next_input until resume, seek sets its time and holds it there, which
// runs main again for an earlier tick (stdcanvas.Browser.Seek, Ended), and
// stop closes the screen, so the program's next_input answers None and its
// main returns.
//
// goal, when given, is a goal lesson's goal, its solution's first frame as
// text, and later its later frame, or "" for a goal that stands still.
// The run then compares what it shows with them, as runForFrame does, and
// calls compared with the answer as soon as it is known
// (pageScreen.compare), so a game that runs on is judged by its first
// frames. A run that ends with no error before that is compared as it
// ended, before done.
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
		d := &drawing{page: pic.Get("page")}
		d.src, _ = text("source")
		if first, ok := text("goal"); ok {
			later, _ := text("later")
			want, err := parseGoal(first, later)
			if err != nil {
				d.page.Call("done", result("", err.Error()))
				continue
			}
			d.goal = &want
		}
		d.screen = clock.Browser(pic.Get("context"))
		d.screen.Record()
		d.screen.OnShow(func(tick int) { d.page.Call("presented", tick) })
		d.events = d.screen.Events()
		drawings = append(drawings, d)
		answers[i] = d.events
	}
	follow(drawings)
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

// follow gives a goal lesson's pictures one input: in a run with a goal
// and a partner picture, the goal's program follows the reader's, whose
// screen the page sends its keys and pointer to (stdcanvas.Browser.Follow).
// The reader's screen answers nothing held through the ticks the lesson
// compares (Quiet), since the goal's frames were recorded with no input,
// so the reader's steering reaches the two programs only after them. A run
// with no goal is left as it is.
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
	reader.screen.Quiet(tourpackages.ScreenTicks)
	for _, d := range drawings {
		if d != reader {
			d.screen.Follow(reader.screen)
		}
	}
}

// run runs the picture's program on its screen, and its tests after, and
// tells the page how it ended. A seek to an earlier tick runs main again
// (stdcanvas.Browser.Ended). Its screen is stopped however the run ends,
// so it leaves the clock and the block's other pictures go on without it.
func (d *drawing) run() {
	ps := &pageScreen{Watch: stdcanvas.NewWatch(d.screen, tourpackages.ScreenTicks), page: d.page, goal: d.goal}
	res := runSource(d.src, ps, true, func() {
		d.screen.Stop()
		d.page.Call("drawn")
	}, func() bool {
		if !d.screen.Ended() {
			return false
		}
		ps.Restart()
		return true
	})
	d.screen.Stop()
	if res.(map[string]any)["error"] == "" {
		ps.compare(true)
	}
	d.page.Call("done", res)
	// The page drops these with the run, and a later call of one would
	// stop the runtime.
	for _, fn := range d.events {
		fn.(js.Func).Release()
	}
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
