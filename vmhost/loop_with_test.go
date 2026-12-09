package vmhost_test

import "testing"

// A `with` in a binding's `else` inside an Iter.loop callback lowers, and
// its override ends with the iteration that made it: the loop finds the
// `with` in any block of the callback's body (irBodyWrites), so its jumps
// restore the scope read at the loop's head.
func TestLoopWith_AWithInABindingElseEndsWithItsIteration(t *testing.T) {
	got := runSourceOutput(t, `import std::io

struct App
    label: String
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{label: "start"})
end

fn show(n: Int)
    io.print("${App.label} ${n}")
end

fn main()
    total =
        Iter.loop(0, fn n ->
            Some(m) = if n < 3 then Some(n) else None else
                with App.label = "stop"
                show(n)
                break n
            end
            show(m)
            n + 1
        end)
    io.print("${total} ${App.label}")
end
`)
	if want := "start 0\nstart 1\nstart 2\nstop 3\n3 start\n"; got != want {
		t.Fatalf("the loop printed %q, want %q", got, want)
	}
}
