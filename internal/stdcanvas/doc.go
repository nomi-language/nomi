// Package stdcanvas is std/canvas/host: the display a program draws on,
// and the two crossings std::canvas makes to it.
//
// # The display
//
// A Display is the screen a machine's program draws on. Its embedder hands
// it to the machine (vmhost.WithDisplay, vm.Machine.WithDisplay), which puts
// it on the context every frame it runs is built over (WithDisplay), as it
// does the file system and the phrases. `present` and `next_input` read it
// from the calling frame (displayOf). With none installed, as under `nomi
// test` and on a machine outside a browser, each traps with NoDisplay,
// which ends the program with that one line. A test of a game's `update`
// and `view` reaches neither crossing, so it runs anywhere.
//
// Present hands the display one frame, which replaces the one before.
// NextInput waits for the display's next tick and answers the input then,
// or false once the display has closed (the reader pressed Stop, the page
// went away, a recording's script ran out). std::canvas's and the `play`
// package's loops end on that answer.
//
// # How a frame crosses
//
// std::canvas declares Draw, Paint, Stroke and Input in Nomi, in a module
// lowered once for the process, so no Go type is theirs at the host
// boundary. A frame crosses as numbers instead, as std/signatures' keys
// cross as codes: each step's code and then its fields (Op, and readStep
// for each code's fields), and the words of its text steps in order. This
// package reads them back into Steps. The codes are std/canvas.nomi's
// `step_codes`, held to this package's reading by vmhost's display tests,
// which present one step of every kind. An input crosses the other way as
// nine numbers, a held key 1, or none once the display has closed.
//
// One table, fields, names each variant's fields in the order `Draw`
// declares them and says where a Step keeps each. The crossing's reader
// follows it, and so does a step's text form: Step.Text writes the `Draw`
// value as Nomi writes it, and ParseFrame reads a frame's text back. The
// tour records a block's first frame as that text and draws it from there
// before the block runs (cmd/nomi-wasm's nomiStill).
//
// # In a browser
//
// Browser (js/wasm only, browser_js.go) is a display over a JavaScript 2D
// drawing context, a canvas's or, in a worker, an OffscreenCanvas's. It
// knows nothing of the page that made it: the web runner's nomi.js hands
// it a context through vmrunner (display_js.go), and the tour can hand it
// one the same way.
//
// Present clears the canvas and sets the stage's transform: the stage,
// StageWidth by StageHeight units, as large as the canvas holds with its
// shape kept, centred, y up. It paints the stage white, clips to it, and
// follows the steps with the context's own calls: Save and Restore are
// save and restore (an unmatched Restore does nothing, and a Save left
// open ends with the frame), Move, Turn and Size are translate, rotate
// and scale, and Opacity sets globalAlpha. A text step is drawn upright,
// the y flip undone around it, centred on its point, 24 units tall, in a
// font stack with emoji faces. The drawing touches the context only by
// Call, Set and its canvas's size, so a test hands it a JavaScript Proxy
// that records them (browser_js_test.go, run under Node by
// scripts/test-js.sh).
//
// Its input lives on the Go side. The page reports what its reader does
// through Key (a KeyboardEvent.code down or up; the arrows and WASD hold
// the four directions), Pointer (in the canvas's pixels, kept in stage
// units), Press and Stop; Events wraps them as JavaScript functions.
// NextInput waits for a tick of a Go ticker, 60 a second, and answers the
// state then: a press since the last tick is a click, and random is drawn
// fresh. A tick due before the call, missed while the program drew, is
// dropped, so a slow frame waits for the next tick. After Stop it answers
// closed.
//
// # Recording
//
// Recording is a display for tests: it hands out a script of inputs, one
// per tick, then reports closed, and keeps every frame presented, whose
// text form (Frame.Text) is one step per line.
package stdcanvas
