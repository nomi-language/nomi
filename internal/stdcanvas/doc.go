// Package stdcanvas is std/canvas/host: the display a program draws on,
// the three crossings std::canvas makes to it, and the one std::sound's
// `play` makes.
//
// # The display
//
// A Display is the screen a machine's program draws on. Its embedder hands
// it to the machine (vmhost.WithDisplay, vm.Machine.WithDisplay), which puts
// it on the context every frame it runs is built over (WithDisplay), as it
// does the file system and the phrases. `present`, `sounding`,
// `next_input` and `play` read it from the calling frame (displayOf). With none
// installed, as under `nomi test` and on a machine outside a browser, each
// traps with NoDisplay, which ends the program with that one line. A test
// of a game's `update`, `view` and `sound` reaches no crossing, so it runs
// anywhere.
//
// Present hands the display one frame, which replaces the one before.
// Sounding hands it what sounds now, which replaces what sounded before:
// each sound as the tick it began at, on the display's count of ticks, and
// its voices. NextInput waits for the display's next tick and answers the input then,
// or false once the display has closed (the reader pressed Stop, the page
// went away, a recording's script ran out). std::canvas's and the `play`
// package's loops end on that answer. Play hands it one sound alone, which
// replaces one handed to it before: a program whose whole job is a sound
// hands it over with std::sound's `play` and is done, drawing no frame and
// waiting for no tick.
//
// std::canvas fixes no size and no keys. A frame names its stage, how
// many units wide and high it is, and the display fits that stage into its
// screen. An input holds every key held and every key pressed since the
// tick before, by the browser's KeyboardEvent.code, which std::canvas
// reads as its Key enum (Key.from_code), the pointer in stage units, and
// each game controller connected ("Controllers"). A library over
// std::canvas, such as lib/play, decides its stage and what its keys mean.
//
// # How a frame and a sound cross
//
// std::canvas's `show` flattens its picture with `picture.steps` and hands
// the list of steps to `present` as it is, with the stage's width and
// height. The adapter internal/hostgen generates for the row reads the
// list into a []Step sized from its length, one Step per element, with no
// second encoding: Step is std::picture's `Step` in the form the generator
// reads an enum into, a Go struct whose first field, Op, is the variant's
// tag (its place in the declaration, from 1) and whose other fields are
// the variants' fields by name, shared where two variants name the same
// one. A Float field is read from the record unboxed, a fill or an
// outline as a *Paint or *Outline, nil for None, a Paint's parts as the
// Ints Nomi holds, a polygon's or a curve's points as Points, a text's
// face, weight and anchor as Face, Weight and Anchor, each the tag of
// its variant as Op is the step's, and its `italic?` as Italic. The
// generator holds Op to the declaration's order
// (internal/hostgen's TestTaggedLayoutMatchesRtTagConstants), and refuses a
// Go field no variant names, or a variant's field with no Go field. An
// input crosses the other way as a tuple of std::canvas's `Input` fields
// in order, after whether the display is still open, with the keys held
// and the keys pressed each as a list of names, which std::canvas collects
// into a Set, the pointer's place as two Floats, unrounded, and the
// controllers as a list of std/canvas/host's `Controller` structs, which
// the generated adapter writes from Controller by field name.
//
// std::canvas's `sounding` flattens each std::sound `Playing` with
// `sound.voices` and hands the list to `sounding` as std/canvas/host's own
// `Playing` structs, which the generated adapter reads by field name into
// Playing and Voice: a voice's start and length in seconds, its source by
// name, a tone's hertz (0 for noise), the hertz it slides to as a
// *float64, nil for none, its volume, and each loudness curve as its
// points, (Float, Float) pairs read as Gains as a polygon's points are
// read as Points. std::sound turns its Durations into seconds (its
// `crossed`, which std::canvas calls for each playing), so its types stay
// as a program reads them. A playing's Began is an Int as Nomi holds it,
// as a Paint's parts are. std::sound's `play` hands `play` the same
// voices, from the same `crossed`, with the sound's length in seconds,
// which runs past its last voice when the sound ends in silence (Played).
//
// One table, fields, names each variant's fields in the order `Step`
// declares them and says where a Step keeps each. A step's text form
// follows it: Step.Text writes the `Step` value as Nomi writes it, and
// ParseFrame reads a frame's text back. A frame's text is its stage on the
// first line, as Nomi writes the `Stage` value, then one step per line. The tour records a block's first frame as
// that text, shapes the block's picture to its stage, and before the block
// runs draws it as a Browser does (cmd/nomi-draw's still), from a list of
// that display's calls the site's build records.
//
// # Controllers
//
// A controller crosses as what it is at one tick (Controller): its slot,
// each stick as an x and a y, each trigger as how far it is pressed, and
// the buttons held and pressed each as a list of their places in the
// browser's standard mapping. std::canvas holds one as its own
// `Controller`, and its one table of places, `standard_place`, names each
// button by its place (0 South, 1 East, 2 West, 3 North, 4 and 5 the
// shoulders, 8 Select, 9 Start, 10 and 11 the stick presses, 12 to 15 the
// D-pad up, down, left and right, 16 Home), so a face button is named by
// where it sits and not by what it is labeled. The places this package
// reads by value are the standard mapping's axes, 0 and 1 the left stick
// and 2 and 3 the right, and its triggers, buttons 6 and 7, which are not
// among the buttons.
//
// A stick is read in one place, stick: its y flipped, since the browser's
// is down and a picture's is up; a radial dead zone of 0.15 read as the
// center; and the rest rescaled so the dead zone's edge is 0 and full tilt
// is 1, its length never over 1. A Pad, a controller as the page reads it
// from the browser (its index, mapping, axes, and each button's value and
// whether it is pressed), becomes a Controller there (Pad.controller).
//
// A display keeps the controllers the page read last (pads): only those
// whose mapping is "standard", since another mapping's places name
// nothing, in order of the browser's index, which stays while a controller
// is connected, so a controller keeps its slot when one before it goes
// away. A button is pressed as a key is: one that goes down is pressed at
// the next tick, held or let go by then, and at no tick after it until it
// goes down again. A browser lists a controller only once a button on it
// has been pressed, and with no controller, or no Gamepad API, a display
// answers none.
//
// # In a browser
//
// Browser (js/wasm only, browser_js.go) is a display over a JavaScript 2D
// drawing context, a canvas's or, in a worker, an OffscreenCanvas's. It
// knows nothing of the page that made it: the web runner's nomi.js hands
// it a context through vmrunner (display_js.go), and the tour hands it one
// through its drawing runner (cmd/nomi-draw's draw.go), a module of its
// own beside the tour's compiler, which boots each program's image with
// vmrunner (vmrunner.WithDisplay).
//
// Present clears the canvas and sets the stage's transform: the frame's
// stage, as large as the canvas holds with its shape kept, centered, y up.
// It paints the stage white, clips to it, and follows the steps with the
// context's own calls: Save and Restore are save and restore (an
// unmatched Restore does nothing, and a Save left open ends with the
// frame), Move, Turn and Scale are translate, rotate and scale, and
// Opacity sets globalAlpha. A text step undoes the stage's y flip around
// it, so it reads upright unless a Scale before it mirrors it. Its font
// is its slant, its weight, its size in units and its face's families
// (faces): the host's fonts of that kind, then faces that have the emoji,
// then the kind's generic family, so an emoji draws in every face. Its
// alignment is which edge of each line is at its point. Its words are
// split into lines at each line break, each line drawn 1.2 sizes below
// the one before and the lines together centered on the point up and down,
// so one line is centered on it. A text of no size draws nothing. An oval
// is an ellipse. A polygon is a closed path
// through its points, and a curve a closed path of cubic Béziers through
// its points (curveSegment, the one place the curve's control points are
// worked out); one of fewer than three points draws nothing. A shape with
// no fill is not filled, so only its outline shows. The drawing touches
// the context only by Call, Set and its canvas's size, so a test hands it
// a JavaScript Proxy that records them (browser_js_test.go, run under Node
// by scripts/test-js.sh).
//
// A page that shapes its canvas to the stage asks to hear of each new
// stage (OnStage): the web runner's page does, since it knows no stage
// before the program's first frame. Before such a frame is drawn the
// canvas takes the stage's shape at its width, and the page then shapes
// the canvas element to match. The tour shapes its canvas to the recorded
// frame's stage before the run and does not ask. When the page's canvas
// changes size it calls Resize, which draws the last frame again at the new
// size.
//
// Its input lives on the Go side. The page reports what its reader does
// through Key (a KeyboardEvent.code down or up, any key but Escape, which
// the page keeps), Pointer (in the canvas's pixels, kept in the units of
// the stage presented last, unrounded), Button (the main button or a touch, down or
// up), Pads (the controllers, which a worker cannot read, so the page
// reads them each animation frame while its picture runs and reports them
// when they change; "Controllers"), LetGo (the canvas lost the keys, so
// nothing held is held any more) and Stop; Events wraps them, Resize,
// Pause, Resume and Seek as JavaScript functions. LetGo leaves the
// controllers, which the page still reads. NextInput waits for a tick of the display's Clock,
// 60 a second, and answers the state then: the keys held, sorted, and the
// presses since the last tick. A key and the button are pressed alike: one
// that goes down is pressed at the next tick, held or let go by then, and
// at no tick after it until it goes down again. A key down that comes
// while the key is held, as the browser's auto-repeat sends one, presses
// nothing. A tick due before the call, missed while the
// program drew, is dropped, so a slow frame waits for the next tick. After
// Stop it answers closed. The display counts the ticks it answers, and
// tells a page that asks (OnShow) each frame it draws and its tick, which
// the tour shows as the picture's "tick 137".
//
// A page that plays sound asks to hear what the program sounds (OnSounds).
// The display keeps what the program said sounds last, each sound with an
// id: a playing with the began and the voices of one that sounded before is
// that sound, and keeps its id, and any other starts and gets the next one
// (sounds.say, which a Recording decides a start by too). At the
// next frame it draws, it tells the page what changed since it last told
// it, once, as a SoundEvent: its tick, the ids of the sounds that stopped
// and the sounds that started, which the page reads as a plain object
// (SoundEvent.Value) and plays from `tick - began` ticks into each. A sound
// that has played to its end is never stopped by an event; the page
// forgets it. Stop and the end of a run tell nothing, since the page ends
// a run's sound with the run. The tour's drawing runner asks for a page
// that has `sounds`. The web runner's page does not ask, so a program run
// there makes no sound.
//
// A page that plays a sound handed over alone asks to hear it (OnPlay).
// The display tells it at once, since such a program draws no frame to
// tell it at, as a Played, which the page reads as a plain object
// (Played.Value): {voices, seconds}, the voices in the form a SoundEvent's
// started sounds carry theirs (voicesValue). A second one replaces the
// first. The tour's drawing runner asks for a page that has `sound`.
//
// The tour pauses a program while the reader cannot see its picture (the
// canvas is out of the window or the page is hidden) and when the reader
// presses Pause. Pause holds the program in its next NextInput, or the one
// it waits in, stops the clock, and lets go of every key and the button,
// as LetGo does, though a press not yet answered is answered after it; a
// key or the button that changes during the pause is ignored. A controller
// that changes during the pause is kept as it is, and a button that went
// down then is pressed at no tick. Resume starts the clock again, and the held call answers at the
// first tick after it, so the program sees one tick for the whole pause
// and goes on from where it was: animate's count of ticks carries on, and
// run's state is kept. The page silences the program's sound when it
// pauses it, so while the display is paused it tells the page no sound. At
// the first frame it draws after Resume it tells a reset: every sound that
// sounds then, each with its id, which the page starts as far into it as
// the program is, or nothing when none sounds. Stop during a pause ends
// the held call with closed.
// A Watch counts the held call once, so a goal lesson's later frame comes
// a pause later, and is the same frame. Which pause is in force is the
// page's to decide: a picture coming back into sight does not resume a
// program the reader paused.
//
// # Seeking
//
// The tour's time slider sets a program's time with Seek: the picture
// shows the frame of the tick chosen, and the program is held there, as
// Pause holds it. A program cannot run backward. For a tick before the one
// it is at, its next NextInput answers closed, its main returns, and its
// runner, which calls Ended each time main returns, runs main again from
// its start on the same display (cmd/nomi-draw's run drops the output of
// a main it runs again). The display then counts from 0, and
// NextInput answers each tick before the one sought at once, with no wait,
// while Present draws none of their frames. Each such tick's input is the
// one the display answered at that tick in this run, its keys held and
// pressed and its controllers among it, which it keeps when asked
// (Record): a run program that read keys or controllers reaches the same
// state. A
// tick past the record is answered with nothing held, and joins the
// record. A live tick after a seek replaces the record from there, since
// the ticks after it are another course of the run. For a tick past the
// one the program is at, it goes on from there the same way, without
// starting again. Once the program has presented the frame of the tick
// sought, or asks for the next input without presenting one, that frame
// is drawn and the program is held; Resume lets it go on from that tick.
// A seek pauses the display, so the replay and the frame of the tick
// sought tell the page no sound, and the first frame after Resume tells it
// the reset of what sounds at that tick. A program that runs again from
// its start sounds nothing until it says what sounds.
// A program whose frames depend on something besides its input and its
// ticks, such as a seed it reads from the system, does not replay the
// same, and a seek shows what the run that starts again draws.
//
// A Watch over a program that runs again watches the run that starts
// again (Restart), which, given the recorded input, shows the same frames
// at the same ticks, so a goal lesson's comparison is the one an
// uninterrupted run would answer. An InStep over two programs drops the
// frame waiting for its pair when either runs again (Restart), so it
// compares no frame from before a seek with one from after.
//
// # Pictures in step
//
// A Clock is the ticks of one or more displays. Each display is on one
// (NewBrowser makes a clock for its display alone, Clock.Browser puts one
// on a clock that exists), and a tick goes to every display on the clock
// at once, when each of them waits for it and none is paused. A program
// that is slow holds the others, and one paused pauses them all, so their
// programs always pass the same count of ticks. A display leaves its clock
// at Stop, and when its program ends (Ended), so the others go on without
// it.
//
// A display may follow another on its clock (Follow): at each tick it
// answers the input its lead answers at that tick, and never its own keys,
// pointer or controllers, so the two programs see the same input. One record holds it,
// the lead's record of the input at each tick, the one a seek replays: the
// follower reads it live and in a replay. Both get a tick at once, and
// either may read it first, so the first to read a live tick decides the
// lead's input for it, under the lead's lock, into that record, and the
// other reads it from there. A live tick after a seek decides its input
// again, since the record from the tick sought on was another course of
// the run. A lead that has left the clock leaves its follower with nothing
// held.
//
// The tour runs a goal lesson whose goal moves as two pictures on one
// clock, the solution on the goal's and the reader's program on theirs,
// and pauses, seeks and stops both together. The solution's display
// follows the reader's from the first tick, so a game's goal follows the
// reader's steering, and the two programs' frames are compared tick by
// tick (InStep, "Comparing frames"). Only the reader's program is heard:
// the drawing runner does not ask the goal's display for its sounds, so
// two programs that sound alike do not sound twice.
//
// # Recording
//
// Recording is a display for tests: it hands out a script of inputs, one
// per tick, then reports closed, and keeps every frame presented, whose
// text form (Frame.Text) is its stage and then one step per line, what
// the program said sounds last (Sounds), and every sound the program
// started, in order (Started): the tick it was at, the count of inputs
// handed out, when the program first said the sound sounds, and the sound.
// A sound starts by the rule the Browser tells a page of a start by
// (sounds.say), so a sound that goes on sounding is kept once. A started
// sound's text form (Started.Text) is its tick and then the playing as Nomi
// writes std/canvas/host's `Playing` value, on one line, in the style of a
// step's; the tour records a block's started sounds as those lines after
// its frames (SoundsText). It keeps the sound handed over alone last
// (Played), whose text form (Played.Text) is its length, `seconds: 0.2`,
// and then each voice as Nomi writes std/canvas/host's `Voice` value, a
// line each; the tour records a sound block as those lines. A Watch hands
// what sounds, and a sound handed over alone, to the display under it as
// they are.
//
// # Comparing frames
//
// Compare decides whether a frame matches a goal: when the two are the
// same stage and steps, which is when their text is the same. Two frames
// on different stages are different pictures, with no sentence. When the
// frames differ on one stage, Compare names the first difference a reader
// can see, in one of the sentences it declares: a different number of
// shapes, the same shapes in another order, or, at the first shape that
// differs, a different kind, size, color or place, or for words a
// different face, weight, slant or anchor. A shape is a Circle, Oval,
// Rectangle, Line, Text, Polygon or Curve step, placed by the Move, Turn
// and Scale steps before it in its Save, so a shape grown after a move is
// in another place than one moved after it grows. Its place is where its
// center lands, and for a polygon or a curve where its first point lands.
// Its size is its own measures (a polygon's and a curve's are the width
// and height of the box around its points, a text's is its size) grown by
// those Scale steps, by the square root of how much they grow its area,
// and its color is its fill or that it has none (a line's color), its
// outline's color and its opacity, the last Opacity step before it in its
// Save. A difference none of these names (a turn, a mirror, a stretch
// that keeps the area, other words, other points in the same box, the same
// size drawn by other steps) answers no sentence.
//
// The tour's goal lessons check a reader's picture against a goal whose
// picture may move. A goal's record is two frames, which a Watch over the
// run's display keeps (Seen): the first frame the program presents, and
// the frame on the screen when it asks for the input after a later tick,
// the last tick of the tour's recording screen (TourTicks).
// A program that asks fewer times, one that shows a picture once or whose
// screen closes sooner, shows no later frame, and a goal whose program has
// ended by then records none. CompareSeen compares the first frames, and
// when the goal has a later frame the later ones, each with Compare. Its
// sentence is Compare's for the first frames, or for the later ones
// StartsRight and then Compare's sentence, or StopsMoving for a run with
// no later frame, and it says which frames differ. The doctest, which
// refuses a lesson whose starter already matches its goal, the tour's run
// where the page cannot draw (nomiRun, mode "frame"), and its drawing run
// beside a goal that stands still judge a run this way.
//
// Beside a goal that moves, the tour's drawing run (cmd/nomi-draw's
// draw.go) runs the solution on the goal's picture, on the reader's input,
// and judges the reader's run by it instead (InStep): the frame each
// program draws at a tick (Browser.OnShow) with the other's at that tick,
// with Compare, for every tick both draw. InStep keeps only the frame
// waiting for its pair. It settles a difference at the first tick whose
// frames differ, and a match once the frames have been the same at every
// tick through TourTicks, and goes on comparing after a match to settle
// the first difference after it. Each is told once, and nothing after a
// difference, and nothing once either run has ended (End). A run that
// ends with nothing told is judged by the goal's record, as the doctest
// judges it.
package stdcanvas
