package stdcanvas

import "fmt"

// TourTicks is how many ticks a recorded run of a tour block that draws
// runs for before its screen closes (TourScreen). A program still running at
// this tick is an animation, and its later frame, a goal lesson's goal's
// among them, is the one it shows at this tick (Watch).
const TourTicks = 30

// TourScreen is the screen a recorded run of a tour block draws on:
// TourTicks ticks of nothing held, then closed, so a game's main returns
// and its tests run. Every run whose output is held to a record draws on
// one (vmhost's TestTourDoctests, internal/expectation's runTourBlock,
// which TestExpectation_Tour records and the debug-machine and objects
// harnesses compare, and internal/vm's asTourBlock), so a block that draws
// has one transcript, and so does a goal lesson's run where the page cannot
// draw (cmd/nomi-wasm's nomiRun, mode "frame"); the page's run draws on the
// reader's canvas instead (cmd/nomi-draw).
func TourScreen() *Recording {
	return NewRecording(make([]Input, TourTicks)...)
}

// ParseGoal reads a goal lesson's goal as the page hands it over: first,
// its solution's first frame as text (Frame.Text), and later, its frame
// at TourTicks, or "" for a goal whose program has ended by then.
func ParseGoal(first, later string) (Seen, error) {
	var goal Seen
	var err error
	if goal.First, err = ParseFrame(first); err != nil {
		return goal, fmt.Errorf("the goal is no frame: %w", err)
	}
	if later == "" {
		return goal, nil
	}
	frame, err := ParseFrame(later)
	if err != nil {
		return goal, fmt.Errorf("the goal's later frame is no frame: %w", err)
	}
	goal.Later = &frame
	return goal, nil
}

// Judge is how yours, what a run showed, compares with goal, a goal
// lesson's recorded goal (CompareSeen), at tick 0, or at TourTicks for a
// run that starts right.
func Judge(goal, yours Seen) Verdict {
	matches, difference, later := CompareSeen(goal, yours)
	tick := 0
	if later {
		tick = TourTicks
	}
	return Verdict{Matches: matches, Difference: difference, Tick: tick}
}

// Answer is v as the tour's page reads it: `{ frame, matches, difference,
// tick }`, frame the run's first frame, first, as text (Frame.Text).
func (v Verdict) Answer(first Frame) map[string]any {
	return map[string]any{"frame": first.Text(), "matches": v.Matches, "difference": v.Difference, "tick": v.Tick}
}
