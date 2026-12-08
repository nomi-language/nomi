package vmhost_test

import "testing"

// A std/channels function imported by name and called bare (`send(tx, v)`,
// `receive(rx)`, `buffered<T>(n)`) lowers as its qualified spelling does:
// channelSignature reads the checker's instantiated signature at the
// callee's reference, whichever spelling the call uses.
func TestChannels_ABareImportedFunctionRuns(t *testing.T) {
	got := runSourceOutput(t, `import
    std::channels.Receiver
    std::channels.Sender.{send, close}
    std::channels.Receiver.{receive}
    std::channels.Channel.{buffered}
    std::io
end

fn main()
    ch = buffered<Display>(4)
    _a = send(ch.sender, 7)
    _b = send(ch.sender, "x")
    close(ch.sender)
    io.inspect(receive(ch.receiver) |> Option.map(fn d -> "${d}"))
    io.inspect(Receiver.receive(ch.receiver) |> Option.map(fn d -> "${d}"))
    io.inspect(receive(ch.receiver) |> Option.map(fn d -> "${d}"))
end
`)
	if want := "Some(\"7\")\nSome(\"x\")\nNone\n"; got != want {
		t.Fatalf("the program printed %q, want %q", got, want)
	}
}
