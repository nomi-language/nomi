package tourpackages

import "github.com/nomi-language/nomi/internal/stdcanvas"

// ScreenTicks is how many ticks a recorded run of a tour block that draws
// runs for before its screen closes (Screen). A program still running at
// this tick is an animation, and its later frame, a goal lesson's goal's
// among them, is the one it shows at this tick (stdcanvas.Watch).
const ScreenTicks = 30

// Screen is the screen a recorded run of a tour block draws on:
// ScreenTicks ticks of nothing held, then closed, so a game's main returns
// and its tests run. Every run whose output is held to a record draws on
// one (vmhost's TestTourDoctests, internal/expectation's runTourBlock,
// which TestExpectation_Tour records and the debug-machine and objects
// harnesses compare, and internal/vm's asTourBlock), so a block that draws
// has one transcript, and so does a goal lesson's run where the page cannot
// draw (cmd/nomi-wasm's nomiRun, mode "frame"); the page's run draws on the
// reader's canvas instead.
func Screen() *stdcanvas.Recording {
	return stdcanvas.NewRecording(make([]stdcanvas.Input, ScreenTicks)...)
}
