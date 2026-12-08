package vmhost_test

import (
	"bytes"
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
		if !strings.HasPrefix(got, "Stage{width: 400, height: 300}\nCircle{radius: "+radius+".0,") {
			t.Fatalf("frame %d:\n%s\nwant the default stage and a circle of radius %s", i, got, radius)
		}
	}
}

// A std function imported by name and called bare with a named argument
// places it as the qualified call does: `encode(b, padded: False)` after
// `import std::base64.{encode}` is `base64.encode(b, padded: False)`, in
// the written order or another, and as a pipeline stage. It was declined,
// "this call to `encode` is not supported yet".
func TestBareStdCall_PlacesANamedArgument(t *testing.T) {
	out := runOutput(t, `import
    std::base64.{encode}
    std::io
end

fn main()
    b = String.to_bytes("hi")
    io.print(encode(b, padded: False))
    io.print(encode(padded: False, data: b))
    io.print(encode(data: b))
    io.print(b |> encode(padded: False))
end
`)
	if want := "aGk\naGk\naGk=\naGk\n"; out != want {
		t.Fatalf("output %q, want %q", out, want)
	}
}

// A bare call of a std type's function, imported by name, that names some
// arguments: one past a default it leaves out (`grouping`), one before a
// trailing default it leaves out (`min_digits`), every argument by name in
// another order, and a function of two defaults given both by name, plain
// and piped. Given all of them, `round(x, scale: 0, mode: ...)` was an
// internal compiler error ("lowerNode reached with *ast.NamedArg").
func TestBareStdCall_NamedArgumentsWithOtherDefaults(t *testing.T) {
	out := runOutput(t, `import
    std::decimal.RoundingMode
    std::float.Float.{round}
    std::int.Int.{format}
    std::io
end

fn main()
    io.print(format(7, Locale"en", min_digits: 3))
    io.print(format(1234567, Locale"en", grouping: False))
    io.print(format(min_digits: 5, n: 1234, locale: Locale"en", grouping: False))
    io.print(round(2.5, scale: 0, mode: RoundingMode.HalfUp))
    io.print(2.5 |> round(mode: RoundingMode.HalfUp, scale: 0))
end
`)
	if want := "007\n1234567\n01234\n3.0\n3.0\n"; out != want {
		t.Fatalf("output %q, want %q", out, want)
	}
}

// A bare named std call inside an assertion subject, where a qualified
// call's operands are recorded by the slots they fill: written in order, in
// another order, piped, and leaving a default out.
func TestBareStdCall_NamedArgumentsInAnAssertion(t *testing.T) {
	t.Setenv("NOMI_COLOR", "never")
	const name = "bare_named_assert_test.nomi"
	p, err := vmhost.LoadSource(name, `import
    std::base64.{encode}
    std::int.Int.{format}
end

test "bare named calls in assertions"
    b = String.to_bytes("hi")
    assert encode(b, padded: False) == "aGk"
    assert encode(padded: False, data: b) == "aGk"
    assert b |> encode(padded: False) == "aGk"
    assert format(7, Locale"en", min_digits: 3) == "007"
end
`)
	if err != nil {
		t.Fatalf("the front end rejects the program: %v", err)
	}
	var buf bytes.Buffer
	rep := vmhost.NewTestReport(&buf)
	p.Test(&buf, rep, name, vmhost.TestOptions{}, func(n string) string { return vmhost.TestName(name, n) })
	rep.Summary()
	out := buf.String()
	if strings.Contains(out, "BLOCKED") || !strings.Contains(out, "1 passed, 0 failed") {
		t.Fatalf("want one passing case:\n%s", out)
	}
}

// An iteration function imported by name takes its callback by name as
// `Iter.find(xs, f: big)` does, widened to the signaling form, so a named
// function that uses `continue` or `break` runs as the callback. A seeded
// one (`reduce`) places its own `from:` and `f:`, as the qualified call's
// route does.
func TestBareStdCall_NamedIterationCallback(t *testing.T) {
	out := runOutput(t, `import
    std::io
    std::iter.Iter.{find, map, reduce}
end

fn big?(x: Int) -> Bool
    if x < 0 then continue
    x > 1
end

fn double(x: Int) -> Int
    if x > 2 then break
    x * 2
end

fn keep(acc: Int, x: Int) -> Int
    if x < 0 then continue
    acc + x
end

fn main()
    io.print(find([-5, 1, 5, 9], f: big?))
    io.print(map([1, 2, 3, 4], f: double) |> Iter.to_list())
    io.print(reduce([1, -2, 3], from: 10, f: keep))
end
`)
	if want := "Some(5)\n[2, 4]\n14\n"; out != want {
		t.Fatalf("output %q, want %q", out, want)
	}
}
