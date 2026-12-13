package vmhost_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/vmhost"
)

// The `play` package's game, run as a block of the beginners' book runs
// it, with lib/play attached (bookSource), over a recording display.

const shipGame = `import
    std::picture.{self, Picture}
    play.{self, Input}
end

struct Ship
    x: Float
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
    picture.text("🚀") |> picture.move(ship.x, -100)
end

fn main()
    play.game(Ship{x: 0}, update, view)
end
`

// game shows the start and each state update answers, one per input. The
// right arrow and D both hold right, and another key held beside them
// changes nothing.
func TestPlay_GameMovesTheShip(t *testing.T) {
	right := vmhost.DisplayInput{Keys: []string{"ArrowRight"}}
	letter := vmhost.DisplayInput{Keys: []string{"KeyD", "KeyQ"}}
	rec := vmhost.NewRecordingDisplay(right, letter, right)
	if _, err := runDrawing(t, shipGame, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	frames := rec.Frames()
	if len(frames) != 4 {
		t.Fatalf("game presented %d frames over 3 inputs, want 4", len(frames))
	}
	for i, f := range frames {
		if f.Stage != (stdcanvas.Stage{Width: 400, Height: 300}) || len(f.Steps) < 2 || f.Steps[1].Op != stdcanvas.OpMove || f.Steps[1].X != float64(4*i) || f.Steps[1].Y != -100 {
			t.Errorf("frame %d is not the ship at x %d:\n%s", i, 4*i, f.Text())
		}
	}
}

// A game's input carries the pointer as the mouse, a press as a click, and
// a random number from 0 to 99 that is not the same every tick.
func TestPlay_GameInputHasTheMouseAndARandomNumber(t *testing.T) {
	src := `import
    std::picture.{self, Picture}
    play.{self, Input}
end

fn update((Float, Float, Bool, Int), input: Input) -> (Float, Float, Bool, Int)
    (input.mouse_x, input.mouse_y, input.clicked, input.random)
end

fn view(seen: (Float, Float, Bool, Int)) -> Picture
    (x, y, clicked, random) = seen
    picture.group([
        picture.circle(Int.to_float(random + 1)) |> picture.move(x, y),
        picture.text(if clicked then "c" else "-"),
    ])
end

fn main()
    play.game((0.0, 0.0, False, 0), update, view)
end
`
	const ticks = 50
	script := make([]vmhost.DisplayInput, ticks)
	script[0] = vmhost.DisplayInput{PointerX: -30.5, PointerY: 40, PointerDown: true, PointerPressed: true}
	script[1] = vmhost.DisplayInput{PointerX: -30.5, PointerY: 40, PointerDown: true}
	rec := vmhost.NewRecordingDisplay(script...)
	if _, err := runDrawing(t, src, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	frames := rec.Frames()
	if len(frames) != ticks+1 {
		t.Fatalf("game presented %d frames over %d inputs, want %d", len(frames), ticks, ticks+1)
	}
	// Each frame after the first: Save, Move, Circle, Restore, Text.
	at := func(f stdcanvas.Frame) (x, y, radius float64, words string) {
		if len(f.Steps) != 5 {
			t.Fatalf("a frame of %d steps:\n%s", len(f.Steps), f.Text())
		}
		return f.Steps[1].X, f.Steps[1].Y, f.Steps[2].Radius, f.Steps[4].Words
	}
	if x, y, _, words := at(frames[1]); x != -30.5 || y != 40 || words != "c" {
		t.Errorf("after a press at -30.5, 40: the circle at %v, %v and %q, want -30.5, 40 and a click", x, y, words)
	}
	if _, _, _, words := at(frames[2]); words != "-" {
		t.Errorf("the button still held is a click again: %q", words)
	}
	randoms := map[float64]bool{}
	for _, f := range frames[1:] {
		_, _, radius, _ := at(f)
		if radius < 1 || radius > 100 {
			t.Fatalf("random %v is outside 0 to 99", radius-1)
		}
		randoms[radius] = true
	}
	if len(randoms) < 5 {
		t.Errorf("%d ticks gave %d different random numbers", ticks, len(randoms))
	}
}

// A game builds only for the browser, and a program that only computes
// pictures builds everywhere.
func TestCheckTarget_AGameBuildsOnlyForTheBrowser(t *testing.T) {
	load := func(src string) *vmhost.Program {
		p, _, err := vmhost.LoadMarked(bookSource(t, src), t.TempDir())
		if err == nil {
			err = p.LoadTests()
		}
		if err != nil {
			t.Fatalf("the program does not load: %v", err)
		}
		return p
	}
	game := load(shipGame)
	pictures := load(`import
    std::io
    std::picture
end

fn main()
    io.print(Debug.inspect(picture.steps(picture.circle(1))))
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
