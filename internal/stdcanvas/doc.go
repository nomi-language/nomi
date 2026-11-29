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
// run` on a desktop and `nomi test`, each traps with NoDisplay, which ends
// the program with that one line. A test of a game's `update` and `view`
// reaches neither crossing, so it runs anywhere.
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
// # Recording
//
// Recording is a display for tests: it hands out a script of inputs, one
// per tick, then reports closed, and keeps every frame presented, whose
// text form (Frame.Text) is one step per line.
package stdcanvas
