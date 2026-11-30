package vmhost_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// A std function imported by name and called bare, leaving a defaulted
// parameter out, fills it as the qualified call does: `encode(b)` after
// `import std::base64.{encode}` is `base64.encode(b)`, `padded` left to
// True. Plain and as a pipeline stage. It was declined, "this call to
// `encode` is not supported yet".
func TestBareStdCall_FillsALiteralDefault(t *testing.T) {
	out := runOutput(t, `import
    std::base64.{encode}
    std::io
end

fn main()
    io.print(encode(String.to_bytes("hi")))
    io.print(String.to_bytes("h") |> encode())
end
`)
	if want := "aGk=\naA==\n"; out != want {
		t.Fatalf("output %q, want %q", out, want)
	}
}

// The same for a default whose type the std module declares: `show(p)`
// after `import std::canvas.show` leaves `stage: Stage = Stage{width: 400,
// height: 300}` to std/canvas, plain and piped, and each frame is on that
// stage.
func TestBareStdCall_FillsAStructDefaultOfItsModule(t *testing.T) {
	src := `import
    std::canvas.show
    std::picture.{circle}
end

fn main()
    show(circle(60))
    circle(30) |> show()
end
`
	rec := vmhost.NewRecordingDisplay()
	if _, err := runDrawing(t, src, vmhost.WithDisplay(rec)); err != nil {
		t.Fatal(err)
	}
	frames := rec.Frames()
	if len(frames) != 2 {
		t.Fatalf("show presented %d frames, want 2", len(frames))
	}
	for i, radius := range []string{"60", "30"} {
		got := frames[i].Text()
		if !strings.HasPrefix(got, "Stage{width: 400, height: 300}\nCircle{radius: "+radius+",") {
			t.Fatalf("frame %d:\n%s\nwant the default stage and a circle of radius %s", i, got, radius)
		}
	}
}
