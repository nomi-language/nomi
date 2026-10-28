package irbuild

import "testing"

// TestIRInspectChannel_Runs renders a channel's Debug: a half reads
// `<channel>` (rt.ChannelInspectText) through Debug.inspect and dbg, a
// `Channel<T>` reads as the struct std declares, its two halves in
// declaration order, and a struct holding one renders it through its
// derived Debug. Counter's derived Debug is what message_loop's
// `Config.inspect` calls; before, the builder declined it and the
// retained `Config.inspect` called a body no module retained. A task reads
// `<task>`, through the same arm.
func TestIRInspectChannel_Runs(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	const src = `import std/channels.Channel
import std/io
import std/tasks.Task

struct Counter {
    inbox: Channel<Int>
}

struct Config {
    counter: Counter
}

fn main() {
    c = Channel.buffered<Int>(1)
    io.print(Debug.inspect(c.sender))
    dbg c.receiver
    io.print(Debug.inspect(c))
    io.inspect(#Config{counter: #Counter{inbox: c}})
    concurrent {
        t = Task.spawn(fn -> 1)
        io.print(Debug.inspect(t))
        _ = Task.await(t)
    }
}
`
	irRunSource(t, src, "<channel>\n"+
		"dbg line 16: c.receiver = <channel>\n"+
		"#Channel{sender: <channel>, receiver: <channel>}\n"+
		"#Config{counter: #Counter{inbox: #Channel{sender: <channel>, receiver: <channel>}}}\n"+
		"<task>\n")
}
