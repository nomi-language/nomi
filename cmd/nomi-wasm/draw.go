//go:build js && wasm

package main

import (
	"syscall/js"

	"github.com/nomi-language/nomi/internal/stdcanvas"
)

// A block that draws runs on its own goroutine, since its main waits for
// each tick (std::canvas's next_input) and a Go function JavaScript calls
// must not block. vmrunner's calls_js.go runs a page's calls the same way.
// nomiDraw starts the run and returns at once; the run reports to the page
// through the object it was given. One drawing run is live at a time:
// starting one stops the one before (its screen's Stop) and waits for it to
// return before loading the next.

// liveRun is a drawing run that has started and not yet returned.
type liveRun struct {
	screen *stdcanvas.Browser
	done   chan struct{}
}

// live is the drawing run in progress, or nil. A js/wasm program has one
// thread, and nothing blocks between a read of it and the write after.
var live *liveRun

// pageScreen is the screen a drawing run draws on: a Browser over the
// page's canvas that tells the page of each frame it presents, which the
// page's frame budget counts. For a goal lesson it holds the goal, and
// tells the page once how the first frame compares with it.
type pageScreen struct {
	*stdcanvas.Browser
	page js.Value
	goal *stdcanvas.Frame // nil when the run has no goal
	// compared is set once the page has heard the comparison.
	compared bool
}

func (s *pageScreen) Present(frame stdcanvas.Frame) {
	s.Browser.Present(frame)
	s.compare(frame)
	s.page.Call("presented")
}

// compare tells the page how yours, the run's first frame, compares with
// the goal, the first time it is called in a run with a goal.
func (s *pageScreen) compare(yours stdcanvas.Frame) {
	if s.goal == nil || s.compared {
		return
	}
	s.compared = true
	s.page.Call("compared", comparison(*s.goal, yours))
}

// draw starts args[0], a block that draws, on args[1], a 2D drawing
// context (an OffscreenCanvas's, in the worker), and returns the functions
// the page calls with what its reader does: key(code, down), pointer(x, y),
// button(down), letGo(), resize(width, height) and stop()
// (stdcanvas.Browser.Events). args[2] is the page's side:
//
//	{ presented(), drawn(), done({ output, error, stage }), compared({ frame, matches, difference }) }
//
// presented is called after each frame the program presents, drawn once its
// main has returned (its tests run after), and done with what nomiRun
// answers for the block, its tests' report included. stop closes the
// screen, so the program's next_input answers None and its main returns.
//
// args[3], when given, is a goal lesson's goal, its solution's first frame
// as text. The run then compares its first frame with it, as runForFrame
// does, and calls compared with the answer as soon as that frame is
// presented, so a game that runs on is judged by its first frame. A run
// that ends with no error and no frame is compared as an empty frame,
// before done.
func draw(this js.Value, args []js.Value) any {
	if len(args) < 3 {
		return nil
	}
	src, page := args[0].String(), args[2]
	var goal *stdcanvas.Frame
	if len(args) > 3 && args[3].Type() == js.TypeString {
		want, err := parseGoal(args[3].String())
		if err != nil {
			page.Call("done", result("", err.Error()))
			return nil
		}
		goal = &want
	}
	screen := stdcanvas.NewBrowser(args[1])
	events := screen.Events()
	before := live
	run := &liveRun{screen: screen, done: make(chan struct{})}
	live = run
	go func() {
		defer close(run.done)
		if before != nil {
			before.screen.Stop()
			<-before.done
		}
		ps := &pageScreen{Browser: screen, page: page, goal: goal}
		res := runSource(src, ps, true, func() {
			screen.Stop()
			page.Call("drawn")
		})
		if res.(map[string]any)["error"] == "" {
			ps.compare(stdcanvas.Frame{})
		}
		page.Call("done", res)
		if live == run {
			live = nil
		}
		// The page drops these with the run, and a later call of one would
		// stop the runtime.
		for _, fn := range events {
			fn.(js.Func).Release()
		}
	}()
	return events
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
