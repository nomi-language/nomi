package tourpackages

import "github.com/nomi-language/nomi/internal/stdcanvas"

// ScreenTicks is how many ticks a recorded run of a tour block that draws
// runs for before its screen closes (Screen).
const ScreenTicks = 30

// Screen is the screen a recorded run of a tour block draws on:
// ScreenTicks ticks of nothing held, then closed, so a game's main returns
// and its tests run. Every run whose output is held to a record draws on
// one (vmhost's TestTourDoctests, internal/expectation's runTourBlock,
// which TestExpectation_Tour records and the debug-machine and objects
// harnesses compare, and internal/vm's asTourBlock), so a block that draws
// has one transcript; the page's run draws on the reader's canvas instead.
func Screen() *stdcanvas.Recording {
	return stdcanvas.NewRecording(make([]stdcanvas.Input, ScreenTicks)...)
}
