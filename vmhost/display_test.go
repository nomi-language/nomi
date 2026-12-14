package vmhost_test

import (
	"bytes"
	"context"
	"fmt"
	"reflect"
	"runtime"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/tourpackages"
	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/vmhost"
)

// runDrawing loads src, one file, as a block of the beginners' book holds
// it (bookSource), with opts, runs its main and answers what it printed and
// how the run ended.
func runDrawing(t *testing.T, src string, opts ...vmhost.Option) (string, error) {
	t.Helper()
	p, _, err := vmhost.LoadMarked(bookSource(t, src), t.TempDir(), opts...)
	if err != nil {
		t.Fatalf("the program does not load: %v", err)
	}
	var out bytes.Buffer
	err = p.Run(context.Background(), &out, nil, false)
	return out.String(), err
}

// bookSource is src, one file, as a block of the beginners' book holds it,
// main.nomi beside a nomi.toml that names the tour packages it imports, and
// as the tour loads it, with those packages attached (tourpackages.Source).
func bookSource(t *testing.T, src string) string {
	t.Helper()
	block := "// FILE: main.nomi\n" + src + "\n// FILE: nomi.toml\n[package]\nname = \"picture\"\nentry_points = [\"main\"]\n\n[dependencies]\n"
	for _, name := range tourpackages.Imported(src) {
		block += tourpackages.Entry(name) + "\n"
	}
	attached, err := tourpackages.Source(block)
	if err != nil {
		t.Fatalf("the tour does not load the program: %v", err)
	}
	return attached
}

// show presents one frame, the steps picture.steps answers for its
// picture, on the stage 400 by 300 when the program names none.
func TestDisplay_ShowPresentsOneFrame(t *testing.T) {
	src := `import
    std::canvas
    std::picture
end

fn main()
    picture.group([
        picture.circle(60) |> picture.fill(.Yellow),
        picture.text("🚀") |> picture.scale(300%) |> picture.move(0, 80),
    ])
    |> canvas.show()
end
`
	rec := vmhost.NewRecordingDisplay()
	if _, err := runDrawing(t, src, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	frames := rec.Frames()
	if len(frames) != 1 {
		t.Fatalf("show presented %d frames, want 1", len(frames))
	}
	want := `Stage{width: 400, height: 300}
Circle{radius: 60.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Save
Move{x: 0.0, y: 80.0}
Save
Scale{wide: 3.0, tall: 3.0}
Text{words: "🚀", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
`
	if got := frames[0].Text(); got != want {
		t.Errorf("the frame reads\n%s\nwant\n%s", got, want)
	}
}

// Each kind of step std::picture declares reaches the display as the step
// the picture paints, which holds std/canvas.nomi's codes to
// internal/stdcanvas's reading of them. A stretch by a third across and
// a mirror up and down, and a length, a place or an angle that is part of
// a unit, arrive as the same Floats, with nothing rounded on the way.
func TestDisplay_EveryStepReachesTheDisplayAsWritten(t *testing.T) {
	src := `import
    std::angle.Angle
    std::canvas.{self, Stage}
    std::picture.{self, Picture}
end

fn edged(shape: Picture) -> Picture
    shape |> picture.fill(.Red) |> picture.outline(.Rgb(1, 2, 3), thickness: 4)
end

fn main()
    picture.group([
        picture.circle(9.5) |> picture.fill(.Red),
        picture.rectangle(2, 3.25) |> edged(),
        picture.line(1, -2.5) |> picture.outline(.Red, thickness: 0.5),
        picture.circle(4.5) |> picture.fill(.Transparent) |> picture.outline(.Rgb(1, 2, 3), thickness: 0.75),
        picture.oval(6, 2.5) |> edged(),
        picture.text("🚀") |> edged(),
        picture.text("two\nlines", size: 12.5, face: .Serif, weight: .Bold, italic?: True, anchor: .Left)
        |> picture.fill(.Red),
        picture.polygon([(0, 0), (-10.5, 5), (3, -4)]) |> edged(),
        picture.curve([(0, 0), (-10.5, 5), (3, -4)]) |> picture.fill(.Transparent),
    ])
    |> picture.fade(75%)
    |> picture.stretch(1.0 / 3.0, -2.5)
    |> picture.turn(Angle"22.5deg")
    |> picture.move(-3, 0.5)
    |> canvas.show(Stage{width: 640, height: 360})
end
`
	rec := vmhost.NewRecordingDisplay()
	if _, err := runDrawing(t, src, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	frames := rec.Frames()
	if len(frames) != 1 {
		t.Fatalf("presented %d frames, want 1", len(frames))
	}
	want := `Stage{width: 640, height: 360}
Save
Move{x: -3.0, y: 0.5}
Save
Turn{degrees: 22.5}
Save
Scale{wide: 0.3333333333333333, tall: -2.5}
Save
Opacity{amount: 0.25}
Circle{radius: 9.5, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Rectangle{width: 2.0, height: 3.25, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: Some(Outline{color: Paint{red: 1, green: 2, blue: 3}, thickness: 4.0})}
Line{x: 1.0, y: -2.5, color: Paint{red: 255, green: 0, blue: 0}, thickness: 0.5}
Circle{radius: 4.5, fill: None, outline: Some(Outline{color: Paint{red: 1, green: 2, blue: 3}, thickness: 0.75})}
Oval{width: 6.0, height: 2.5, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: Some(Outline{color: Paint{red: 1, green: 2, blue: 3}, thickness: 4.0})}
Text{words: "🚀", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: Some(Outline{color: Paint{red: 1, green: 2, blue: 3}, thickness: 4.0})}
Text{words: "two\nlines", size: 12.5, face: Serif, weight: Bold, italic?: True, anchor: Left, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Polygon{points: [(0.0, 0.0), (-10.5, 5.0), (3.0, -4.0)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: Some(Outline{color: Paint{red: 1, green: 2, blue: 3}, thickness: 4.0})}
Curve{points: [(0.0, 0.0), (-10.5, 5.0), (3.0, -4.0)], fill: None, outline: None}
Restore
Restore
Restore
Restore
`
	if got := frames[0].Text(); got != want {
		t.Errorf("the frame reads\n%s\nwant\n%s", got, want)
	}
	// One step of every kind: a kind added to stdcanvas without a step here
	// fails.
	seen := map[stdcanvas.Op]bool{}
	for _, s := range frames[0].Steps {
		seen[s.Op] = true
	}
	for op := stdcanvas.OpSave; op.String() != fmt.Sprintf("Op(%d)", op); op++ {
		if !seen[op] {
			t.Errorf("no step of kind %s", op)
		}
	}
}

// next_input answers each input of the script in turn and then None.
func TestDisplay_NextInputAnswersTheScriptThenNone(t *testing.T) {
	src := `import
    std::canvas
    std::io
end

fn main()
    io.print(Debug.inspect(canvas.next_input()))
    io.print(Debug.inspect(canvas.next_input()))
end
`
	rec := vmhost.NewRecordingDisplay(vmhost.DisplayInput{
		Keys: []string{"ArrowRight", "KeyW", "Space"}, KeysPressed: []string{"KeyW", "KeyQ"}, PointerX: -7, PointerY: 9.25, PointerDown: true, PointerPressed: true,
		Controllers: []vmhost.DisplayController{
			{Slot: 0, LeftX: 0.5, LeftY: -1, RightTrigger: 0.25, Buttons: []int{0, 12, 6, 17}, ButtonsPressed: []int{9}},
			{Slot: 2, RightX: -1, Buttons: []int{}, ButtonsPressed: []int{}},
		},
	})
	out, err := runDrawing(t, src, vmhost.WithDisplay(rec))
	if err != nil {
		t.Fatal(err)
	}
	// A place no button has, such as a trigger's, is no button.
	want := `Some(Input{keys: Set[ArrowRight, W, Space], keys_pressed: Set[W, Q], pointer_x: -7.0, pointer_y: 9.25, pointer_down: True, pointer_pressed: True, controllers: [` +
		`Controller{slot: 0, left: Stick{x: 0.5, y: -1.0}, right: Stick{x: 0.0, y: 0.0}, left_trigger: 0.0, right_trigger: 0.25, buttons: Set[South, DpadUp], buttons_pressed: Set[Start]}, ` +
		`Controller{slot: 2, left: Stick{x: 0.0, y: 0.0}, right: Stick{x: -1.0, y: 0.0}, left_trigger: 0.0, right_trigger: 0.0, buttons: Set[], buttons_pressed: Set[]}]})` + "\nNone\n"
	if out != want {
		t.Errorf("the program printed\n%s\nwant\n%s", out, want)
	}
}

// run shows view of the start, then view of each state update answers,
// one per input, on the stage it is given, and returns when the display
// closes.
func TestDisplay_RunShowsTheStartThenEachUpdate(t *testing.T) {
	src := `import
    std::canvas.{self, Input, Stage}
    std::picture
end

fn grow(radius: Float, input: Input) -> Float
    if Set.contains?(input.keys, .Space) then radius + 10 else radius + 1
end

fn main()
    canvas.run(5, grow, Stage{width: 640, height: 360}, fn radius -> picture.circle(radius))
end
`
	space := vmhost.DisplayInput{Keys: []string{"Space"}}
	rec := vmhost.NewRecordingDisplay(vmhost.DisplayInput{}, space, vmhost.DisplayInput{})
	if _, err := runDrawing(t, src, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	frames := rec.Frames()
	want := []float64{5, 6, 16, 17}
	if len(frames) != len(want) {
		t.Fatalf("run presented %d frames over 3 inputs, want %d", len(frames), len(want))
	}
	for i, f := range frames {
		if f.Stage != (stdcanvas.Stage{Width: 640, Height: 360}) || len(f.Steps) != 1 || f.Steps[0].Op != stdcanvas.OpCircle || f.Steps[0].Radius != want[i] {
			t.Errorf("frame %d is not a circle of radius %v on the stage 640 by 360:\n%s", i, want[i], f.Text())
		}
	}
}

// soundCount is a recording display that keeps each list of sounds the
// program hands it.
type soundCount struct {
	*vmhost.RecordingDisplay
	heard [][]vmhost.DisplayPlaying
}

func (s *soundCount) Sounding(playing []vmhost.DisplayPlaying) {
	s.heard = append(s.heard, playing)
	s.RecordingDisplay.Sounding(playing)
}

// animate with a sound function, and so run with one, says what sounds only when it
// differs from what sounded before: nothing at the ticks that sound
// nothing, a beep begun at tick 2 once, and nothing once it is gone. Each
// voice reaches the display with its times in seconds.
func TestDisplay_AnimateWithSoundSaysWhatSoundsWhenItChanges(t *testing.T) {
	src := `import
    std::canvas
    std::duration.Duration
    std::picture
    std::pitch.Pitch
    std::sound
end

fn main()
    beep = sound.tone(Pitch"A4", Duration"250ms", .Square) |> sound.after(Duration"500ms")

    canvas.animate(
        sound: fn tick -> if tick >= 2 and tick < 4 then [sound.at(beep, 2)] else [],
        fn tick -> picture.circle(Int.to_float(tick)),
    )
end
`
	rec := &soundCount{RecordingDisplay: vmhost.NewRecordingDisplay(make([]vmhost.DisplayInput, 5)...)}
	if _, err := runDrawing(t, src, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	if n := len(rec.Frames()); n != 6 {
		t.Fatalf("animate with sound presented %d frames over 5 inputs, want 6", n)
	}
	want := [][]vmhost.DisplayPlaying{
		{{Began: rt.SmallInt(2), Voices: []vmhost.DisplayVoice{{Start: 0.5, Length: 0.25, Source: "square", Hertz: 440, Volume: 1, Gains: [][]vmhost.DisplayGain{}}}}},
		{},
	}
	if !reflect.DeepEqual(rec.heard, want) {
		t.Errorf("the display heard %#v, want %#v", rec.heard, want)
	}
}

// sound.play hands the screen its sound alone, its length and its voices
// with their times in seconds, and draws no frame and waits for no tick. A
// second call replaces the first.
func TestDisplay_SoundPlayHandsTheScreenOneSound(t *testing.T) {
	src := `import
    std::duration.Duration
    std::pitch.Pitch
    std::sound
end

fn main()
    sound.tone(Pitch"A5", Duration"1s") |> sound.play()
    sound.tone(Pitch"A4", Duration"200ms", .Square) |> sound.after(Duration"100ms") |> sound.play()
end
`
	rec := vmhost.NewRecordingDisplay(make([]vmhost.DisplayInput, 3)...)
	if _, err := runDrawing(t, src, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	want := vmhost.DisplayPlayed{Seconds: 0.3, Voices: []vmhost.DisplayVoice{{Start: 0.1, Length: 0.2, Source: "square", Hertz: 440, Volume: 1, Gains: [][]vmhost.DisplayGain{}}}}
	if got, ok := rec.Played(); !ok || !reflect.DeepEqual(got, want) {
		t.Errorf("the screen holds %#v, %v, want %#v", got, ok, want)
	}
	if n := len(rec.Frames()); n != 0 {
		t.Errorf("sound.play presented %d frames, want none", n)
	}
	if rec.Sounds() != nil || len(rec.Started()) != 0 {
		t.Errorf("sound.play said what sounds at a tick: %#v", rec.Started())
	}
}

// A program that hands its screen a sound is a sound, one that draws or
// says what sounds at a tick is a picture, and one that builds a sound and
// hands it to neither is neither.
func TestDisplay_PresentsTellsASoundFromAPicture(t *testing.T) {
	const beep = "fn beep() -> sound.Sound\n    sound.tone(Pitch\"A4\", Duration\"200ms\")\nend\n\n"
	imports := func(modules ...string) string {
		return "import\n    std::duration.Duration\n    std::pitch.Pitch\n    std::sound\n    std::" + strings.Join(modules, "\n    std::") + "\nend\n\n" + beep
	}
	for _, c := range []struct {
		name, src     string
		draws, sounds bool
	}{
		{"it plays a sound", imports("io") + "fn main()\n    sound.play(beep())\n    io.print(\"played\")\nend\n", false, true},
		{"it shows a picture", imports("canvas", "picture") + "fn main()\n    _ = beep()\n    canvas.show(picture.circle(1))\nend\n", true, false},
		{"it sounds as it animates", imports("canvas", "picture") + "fn main()\n    canvas.animate(sound: fn tick -> [sound.at(beep(), tick)], fn _ -> picture.circle(1))\nend\n", true, false},
		{"it does both", imports("canvas", "picture") + "fn main()\n    sound.play(beep())\n    canvas.show(picture.circle(1))\nend\n", true, true},
		{"it prints a sound's length", imports("io") + "fn main()\n    io.print(Debug.inspect(sound.length(beep())))\nend\n", false, false},
	} {
		p, err := vmhost.LoadSource("main", c.src)
		if err != nil {
			t.Errorf("%s: the program does not load: %v", c.name, err)
			continue
		}
		if draws, sounds := p.Presents(); draws != c.draws || sounds != c.sounds {
			t.Errorf("%s: Presents answers draws %v, sound %v; want %v, %v", c.name, draws, sounds, c.draws, c.sounds)
		}
	}
}

const animateRocket = `import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(fn tick -> picture.text("🚀") |> picture.move(Int.to_float(tick), 0))
end
`

// animate presents view(0) first and view of the next tick for each input,
// on the stage 400 by 300 when the program names none, and returns when the
// display closes.
func TestDisplay_AnimatePresentsAFramePerTick(t *testing.T) {
	rec := vmhost.NewRecordingDisplay(make([]vmhost.DisplayInput, 3)...)
	if _, err := runDrawing(t, animateRocket, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	frames := rec.Frames()
	if len(frames) != 4 {
		t.Fatalf("animate presented %d frames over 3 inputs, want 4", len(frames))
	}
	for tick, f := range frames {
		if f.Stage != (stdcanvas.Stage{Width: 400, Height: 300}) || len(f.Steps) < 2 || f.Steps[1].Op != stdcanvas.OpMove || f.Steps[1].X != float64(tick) {
			t.Errorf("frame %d is not the rocket at tick %d:\n%s", tick, tick, f.Text())
		}
	}
}

// A long animation runs in constant stack: 10,000 ticks return.
func TestDisplay_ALongAnimationReturns(t *testing.T) {
	const ticks = 10_000
	rec := vmhost.NewRecordingDisplay(make([]vmhost.DisplayInput, ticks)...)
	if _, err := runDrawing(t, animateRocket, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	if n := len(rec.Frames()); n != ticks+1 {
		t.Fatalf("animate presented %d frames over %d inputs, want %d", n, ticks, ticks+1)
	}
}

// arena is a game's frame: a hero and 30 enemies, each drawn from a
// curve, an oval and a circle with fills and outlines, every one moved by
// the tick, so no frame repeats the one before.
const arena = `import
    std::canvas
    std::picture.{self, Picture}
end

fn enemy(i: Int, tick: Int) -> Picture
    x = Int.to_float(i * 13 + tick) - 200
    y = Int.to_float(i * 7) - 100

    picture.group([
        picture.oval(14, 9) |> picture.fill(.Green) |> picture.outline(.Black, thickness: 1),
        picture.curve([(-6, 0), (0, 8), (6, 0), (0, -4)]) |> picture.fill(.Purple) |> picture.outline(.Red),
        picture.circle(2) |> picture.fill(.White) |> picture.move(3, 2),
    ])
    |> picture.move(x, y)
end

fn scene(tick: Int) -> Picture
    hero =
        picture.group([
            picture.curve([(-10, 0), (0, 14), (10, 0), (0, -8)]) |> picture.fill(.Blue),
            picture.circle(4) |> picture.fill(.White) |> picture.outline(.Black),
            picture.text("hero") |> picture.move(0, 20),
        ])
        |> picture.move(Int.to_float(tick), 0)

    enemies = 0..30 |> Iter.map(fn i -> enemy(i, tick)) |> Iter.to_list()
    picture.group([hero, ..enemies])
end

fn main()
    canvas.animate(scene)
end
`

// arenaFrameBytes bounds what one tick of arena allocates: its scene, the
// scene's steps (picture.steps) and the frame's crossing to the display, a
// []Step read from the list. It is about 257 KB of 279 steps, of which the
// crossing is about 66 KB.
const arenaFrameBytes = 300_000

// What a program allocates to show a frame is counted, not timed: the
// bytes the Go runtime allocates over a run of many ticks less a run of few,
// over the ticks between, so loading and the first calls count for
// nothing. A frame's picture crosses to the display once, as its steps.
func TestDisplay_AFrameAllocatesWithinItsBound(t *testing.T) {
	src := bookSource(t, arena)
	allocated := func(ticks int) (uint64, int) {
		rec := vmhost.NewRecordingDisplay(make([]vmhost.DisplayInput, ticks)...)
		p, _, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithDisplay(rec))
		if err != nil {
			t.Fatalf("the program does not load: %v", err)
		}
		var before, after runtime.MemStats
		runtime.GC()
		runtime.ReadMemStats(&before)
		if err := p.Run(context.Background(), &bytes.Buffer{}, nil, false); err != nil {
			t.Fatal(err)
		}
		runtime.ReadMemStats(&after)
		frames := rec.Frames()
		return after.TotalAlloc - before.TotalAlloc, len(frames[len(frames)-1].Steps)
	}
	const few, many = 10, 110
	low, _ := allocated(few)
	high, steps := allocated(many)
	perFrame := (high - low) / (many - few)
	t.Logf("%d bytes a frame of %d steps", perFrame, steps)
	if perFrame > arenaFrameBytes {
		t.Errorf("a frame of %d steps allocates %d bytes, past the bound of %d", steps, perFrame, arenaFrameBytes)
	}
}

// A program run with no display stops at its first drawing, or at the
// sound it hands over, with one line.
func TestDisplay_WithNoDisplayAProgramThatDrawsStops(t *testing.T) {
	for _, src := range []string{`import
    std::canvas
    std::picture
end

fn main()
    picture.empty |> canvas.show()
end
`, `import
    std::sound
end

fn main()
    sound.play(sound.empty)
end
`} {
		_, err := runDrawing(t, src)
		if err == nil {
			t.Fatalf("a program that draws with no display ran to its end:\n%s", src)
		}
		if !strings.Contains(err.Error(), stdcanvas.NoDisplay) {
			t.Errorf("it stopped with %q, want %q", err.Error(), stdcanvas.NoDisplay)
		}
	}
}

// drawTargets are the targets a program that draws is checked against.
var drawTargets = [][2]string{{"linux", "amd64"}, {"darwin", "arm64"}, {"windows", "amd64"}, {"wasip1", "wasm"}, {"js", "wasm"}}

const presentsOnce = `import
    std::canvas.{self, Stage}
    std::picture
end

fn main()
    picture.circle(1) |> canvas.show(Stage{width: 4, height: 3})
end
`

// Only a browser has a screen: a build for any other target refuses a
// program that draws, and one that only builds steps builds everywhere.
func TestCheckTarget_OnlyTheBrowserDraws(t *testing.T) {
	load := func(src string) *vmhost.Program {
		p, err := vmhost.LoadSource("main", src)
		if err != nil {
			t.Fatalf("the program does not load: %v", err)
		}
		return p
	}
	draws := load(presentsOnce)
	steps := load(`import
    std::io
    std::picture
end

fn main()
    io.print(Debug.inspect(picture.steps(picture.circle(1))))
end
`)
	for _, target := range drawTargets {
		command := "nomi build --target " + target[0] + "/" + target[1]
		refused := draws.CheckTarget(command, target[0], target[1], false, nil)
		switch {
		case target[0] == "js" && refused != nil:
			t.Errorf("%s refuses a program that draws:\n%s", command, refused.Error())
		case target[0] != "js" && refused == nil:
			t.Errorf("%s builds a program that draws, which nothing there can show", command)
		case refused != nil && !strings.HasPrefix(refused.Error(), command+": this program draws on a screen"):
			t.Errorf("%s refuses a program that draws with %q", command, refused.Error())
		}
		if refused := steps.CheckTarget(command, target[0], target[1], false, nil); refused != nil {
			t.Errorf("%s refuses a program that only builds steps:\n%s", command, refused.Error())
		}
	}
}

// `nomi run` refuses a program that draws before it starts, unless the
// host gave it a display, and says where it runs.
func TestCheckRun_AProgramThatDrawsRunsInABrowser(t *testing.T) {
	if runtime.GOOS == "js" {
		t.Skip("a js/wasm machine is the browser, which has a screen")
	}
	p, err := vmhost.LoadSource("main", presentsOnce)
	if err != nil {
		t.Fatal(err)
	}
	refused := p.CheckRun("nomi run")
	if refused == nil {
		t.Fatal("nomi run starts a program that draws with nothing to show it")
	}
	var report bytes.Buffer
	refused.Write(&report)
	if !strings.Contains(report.String(), "help: run it in a browser: nomi run --web --open ") {
		t.Errorf("the refusal does not say to run it in a browser:\n%s", report.String())
	}
	if strings.Contains(report.String(), "--allow-unsupported") {
		t.Errorf("the refusal offers a build that cannot draw:\n%s", report.String())
	}
	shown, err := vmhost.LoadSource("main", presentsOnce, vmhost.WithDisplay(vmhost.NewRecordingDisplay()))
	if err != nil {
		t.Fatal(err)
	}
	if refused := shown.CheckRun("nomi run"); refused != nil {
		t.Errorf("nomi run refuses a program whose host gave it a display:\n%s", refused.Error())
	}
}

// A program reads its input when a file of its own reads a field of the
// Input its screen gives it, in a helper file as in main, in an access, a
// field accessor or a pattern, or calls canvas.next_input. A program that
// animates, or runs a step that ignores its input, does not.
func TestDisplay_ReadsInput(t *testing.T) {
	const imports = "import\n    std::canvas.{self, Input}\n    std::picture\nend\n\n"
	const plain = "import\n    std::canvas\n    std::picture\nend\n\n"
	const runs = "fn main()\n    canvas.run(30, grow, fn radius -> picture.circle(radius))\nend\n"
	for _, c := range []struct {
		name, main, helper string
		want               bool
	}{
		{"a helper file reads input.keys",
			"import\n    std::canvas\n    std::picture\n    steer\nend\n\nfn main()\n    canvas.run(30, steer.grow, fn radius -> picture.circle(radius))\nend\n",
			"import std::canvas.Input\n\nfn grow(radius: Float, input: Input) -> Float\n    if Set.contains?(input.keys, .Space) then radius + 1 else radius\nend\n", true},
		{"it animates", plain + "fn main()\n    canvas.animate(fn tick -> picture.circle(Int.to_float(tick)))\nend\n", "", false},
		{"it plays a sound", "import\n    std::sound\nend\n\nfn main()\n    sound.play(sound.empty)\nend\n", "", false},
		{"its step ignores its input", imports + "fn grow(radius: Float, _: Input) -> Float\n    radius + 1\nend\n\n" + runs, "", false},
		{"it destructures its input", imports + "fn grow(radius: Float, input: Input) -> Float\n    Input{keys:, ..} = input\n    if Set.contains?(keys, .Space) then radius + 1 else radius\nend\n\n" + runs, "", true},
		{"it maps a field accessor over inputs", imports + "fn grow(radius: Float, input: Input) -> Float\n    radius + ([input] |> Iter.sum_by(.pointer_x))\nend\n\n" + runs, "", true},
		{"it reads input.controllers", imports + "fn grow(radius: Float, input: Input) -> Float\n    radius + Int.to_float(List.length(input.controllers))\nend\n\n" + runs, "", true},
		{"it calls canvas.next_input", plain + "fn main()\n    picture.circle(30) |> canvas.show()\n    _ = canvas.next_input()\nend\n", "", true},
	} {
		block := "// FILE: main.nomi\n" + c.main
		if c.helper != "" {
			block += "\n// FILE: steer.nomi\n" + c.helper
		}
		block += "\n// FILE: nomi.toml\n[package]\nname = \"picture\"\nentry_points = [\"main\"]\n"
		p, _, err := vmhost.LoadMarked(block, t.TempDir())
		if err != nil {
			t.Errorf("%s: the program does not load: %v", c.name, err)
			continue
		}
		if got := p.ReadsInput(); got != c.want {
			t.Errorf("%s: ReadsInput is %v, want %v", c.name, got, c.want)
		}
	}
}
