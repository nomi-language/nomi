package irbuild

import "testing"

// std's TimedOut marker is inspected alone and inside an Option or a
// Result, as `timer.with_timeout`'s answer holds it.
func TestIRInspectStdMarker_Runs(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	const src = `import std::io
import std::timer.TimedOut

fn main()
    io.inspect(TimedOut)
    m: Option<TimedOut> = Some(TimedOut)
    io.inspect(m)
    r: Result<Unit, TimedOut> = Ok(Unit)
    io.inspect(r)
    e: Result<Unit, TimedOut> = Err(TimedOut)
    io.inspect(e)
    io.print(Debug.inspect(e))
end
`
	irRunSource(t, src, "TimedOut\nSome(TimedOut)\nOk(Unit)\nErr(TimedOut)\nErr(TimedOut)\n")
}
