package vmhost_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/tourpackages"
	"github.com/nomi-language/nomi/vmhost"
)

// The `play` package's entry points, run as a tour block runs them, with
// lib/play attached (tourpackages.Source), over a recording display.

// show presents one frame, the steps play.draw answers for its picture.
func TestPlay_ShowPresentsOneFrame(t *testing.T) {
	src := `import play

fn main()
    play.group([
        play.circle(60) |> play.fill(.Yellow),
        play.text("🚀") |> play.size(300) |> play.move(0, 80),
    ])
    |> play.show()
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
	want := `Circle{radius: 60, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Save
Move{x: 0, y: 80}
Save
Size{percent: 300}
Text{words: "🚀", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Restore
Restore
`
	if got := frames[0].Text(); got != want {
		t.Errorf("the frame reads\n%s\nwant\n%s", got, want)
	}
}

const animateRocket = `import play

fn main()
    play.animate(fn tick -> play.text("🚀") |> play.move(tick, 0))
end
`

// animate presents its first frame at tick 0 and one more for each input,
// and returns when the display closes.
func TestPlay_AnimatePresentsAFramePerTick(t *testing.T) {
	rec := vmhost.NewRecordingDisplay(make([]vmhost.DisplayInput, 3)...)
	if _, err := runDrawing(t, animateRocket, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	frames := rec.Frames()
	if len(frames) != 4 {
		t.Fatalf("animate presented %d frames over 3 inputs, want 4", len(frames))
	}
	for tick, f := range frames {
		if len(f) < 2 || f[1].Op != stdcanvas.OpMove || f[1].X != int64(tick) {
			t.Errorf("frame %d is not the rocket at tick %d:\n%s", tick, tick, f.Text())
		}
	}
}

// A long animation runs in constant stack: 10,000 ticks return.
func TestPlay_ALongAnimationReturns(t *testing.T) {
	const ticks = 10_000
	rec := vmhost.NewRecordingDisplay(make([]vmhost.DisplayInput, ticks)...)
	if _, err := runDrawing(t, animateRocket, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	if n := len(rec.Frames()); n != ticks+1 {
		t.Fatalf("animate presented %d frames over %d inputs, want %d", n, ticks, ticks+1)
	}
}

const shipGame = `import play.{self, Input, Picture}

struct Ship
    x: Int
end

fn update(ship: Ship, input: Input) -> Ship
    if input.left then
        {..ship, x: ship.x - 4}
    else if input.right then
        {..ship, x: ship.x + 4}
    else
        ship
    end
end

fn view(ship: Ship) -> Picture
    play.text("🚀") |> play.move(ship.x, -100)
end

fn main()
    play.game(Ship{x: 0}, update, view)
end
`

// game shows the start and each state update answers, one per input.
func TestPlay_GameMovesTheShip(t *testing.T) {
	right := vmhost.DisplayInput{Right: true}
	rec := vmhost.NewRecordingDisplay(right, right, right)
	if _, err := runDrawing(t, shipGame, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	frames := rec.Frames()
	if len(frames) != 4 {
		t.Fatalf("game presented %d frames over 3 inputs, want 4", len(frames))
	}
	for i, f := range frames {
		if len(f) < 2 || f[1].Op != stdcanvas.OpMove || f[1].X != int64(4*i) || f[1].Y != -100 {
			t.Errorf("frame %d is not the ship at x %d:\n%s", i, 4*i, f.Text())
		}
	}
}

// A game builds only for the browser, and a program that only computes
// pictures builds everywhere.
func TestCheckTarget_AGameBuildsOnlyForTheBrowser(t *testing.T) {
	load := func(src string) *vmhost.Program {
		p, _, err := vmhost.LoadMarked(tourpackages.Source(src), t.TempDir())
		if err != nil {
			t.Fatalf("the program does not load: %v", err)
		}
		return p
	}
	game := load(shipGame)
	pictures := load(`import
    play
    std::io
end

fn main()
    io.print(Debug.inspect(play.draw(play.circle(1))))
end
`)
	for _, target := range drawTargets {
		command := "nomi build --target " + target[0] + "/" + target[1]
		refused := game.CheckTarget(command, target[0], target[1], false, nil)
		switch {
		case target[0] == "js" && refused != nil:
			t.Errorf("%s refuses a game:\n%s", command, refused.Error())
		case target[0] != "js" && refused == nil:
			t.Errorf("%s builds a game, which nothing there can show", command)
		case refused != nil && !strings.HasPrefix(refused.Error(), command+": this program draws on a screen"):
			t.Errorf("%s refuses a game with %q", command, refused.Error())
		}
		if refused := pictures.CheckTarget(command, target[0], target[1], false, nil); refused != nil {
			t.Errorf("%s refuses a program that only computes pictures:\n%s", command, refused.Error())
		}
	}
}
