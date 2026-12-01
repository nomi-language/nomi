//go:build js && wasm

package stdcanvas

// Seeking and clocks shared by several displays, with programs that run
// on the display as the tour's runner runs one (cmd/nomi-wasm's
// runSource): main again from its start while Ended asks.

import (
	"testing"
	"time"
)

// drawn is a frame a display drew: the tick it said, and the frame's own
// count of ticks and of ticks the W key was held at.
type drawn struct{ tick, n, w int }

// counting is a program's frame after n ticks, w of them with W held.
func counting(n, w int) Frame {
	return Frame{Stage: Stage{Width: 400, Height: 300}, Steps: []Step{{Op: OpMove, X: int64(n), Y: int64(w)}}}
}

// countOn runs a program on b that counts its ticks and the ticks W was
// held at and presents counting of them at each tick, as animate and run
// do, and runs it again from its start while b's Ended asks. done is
// closed when it ends for good, and shows hears each frame b draws.
func countOn(b *Browser) (shows chan drawn, done chan struct{}) {
	shows = make(chan drawn, 64)
	b.Record()
	b.OnShow(func(tick int) {
		s := b.last.Steps[0]
		shows <- drawn{tick, int(s.X), int(s.Y)}
	})
	done = make(chan struct{})
	go func() {
		defer close(done)
		for {
			n, w := 0, 0
			b.Present(counting(n, w))
			for {
				in, open := b.NextInput()
				if !open {
					break
				}
				n++
				for _, k := range in.Keys {
					if k == "KeyW" {
						w++
					}
				}
				b.Present(counting(n, w))
			}
			if !b.Ended() {
				return
			}
		}
	}()
	return shows, done
}

// armed waits until every display on c waits for a tick, none paused, so
// a tick sent then goes to all of them.
func armed(t *testing.T, c *Clock) {
	t.Helper()
	for range 5000 {
		c.mu.Lock()
		ok := c.armed
		c.mu.Unlock()
		if ok {
			return
		}
		time.Sleep(time.Millisecond)
	}
	t.Fatal("the clock's displays never all waited for a tick")
}

// see answers the next frame drawn, failing after a while.
func see(t *testing.T, shows chan drawn) drawn {
	t.Helper()
	select {
	case d := <-shows:
		return d
	case <-time.After(5 * time.Second):
		t.Fatal("no frame was drawn")
		return drawn{}
	}
}

// none checks that no frame is drawn for a moment.
func none(t *testing.T, shows chan drawn, what string) {
	t.Helper()
	select {
	case d := <-shows:
		t.Fatalf("%s: a frame was drawn: %+v", what, d)
	case <-time.After(20 * time.Millisecond):
	}
}

// A seek back runs the program again and passes the ticks up to the one
// sought at once, each with the input this run answered at it, and draws
// that tick's frame alone. The program is then held there until Resume,
// and goes on from it with the input of now. A seek forward goes on from
// where the program is, a tick past the record answered with nothing
// held, and a seek to 0 draws the first frame again.
func TestBrowser_ASeekDrawsTheFrameOfItsTickAlone(t *testing.T) {
	ticks := make(chan time.Time, 1)
	b := newBrowser(newFakeContext(800, 600).value, ticks)
	shows, done := countOn(b)
	if d := see(t, shows); d != (drawn{0, 0, 0}) {
		t.Fatalf("the first frame: %+v", d)
	}
	// Ticks 1 to 5, W held at ticks 2 and 3.
	for tick := 1; tick <= 5; tick++ {
		b.Key("KeyW", tick == 2 || tick == 3)
		armed(t, b.clock)
		ticks <- fresh()
		if d := see(t, shows); d.tick != tick || d.n != tick {
			t.Fatalf("tick %d drew %+v", tick, d)
		}
	}
	b.Key("KeyW", false)

	b.Seek(3)
	if d := see(t, shows); d != (drawn{3, 3, 2}) {
		t.Fatalf("a seek back to tick 3 drew %+v, want tick 3 with W seen at 2 ticks", d)
	}
	none(t, shows, "after the seek")

	// Held: a tick goes to no one.
	b.Key("KeyW", true)
	ticks <- fresh()
	none(t, shows, "a tick while held")
	b.Resume()
	b.Key("KeyW", true)
	if d := see(t, shows); d != (drawn{4, 4, 3}) {
		t.Fatalf("after Resume: %+v, want tick 4 with W seen at 3 ticks", d)
	}

	// Forward, past the record of 4 ticks: from here, no key held.
	b.Seek(7)
	if d := see(t, shows); d != (drawn{7, 7, 3}) {
		t.Fatalf("a seek forward to tick 7: %+v, want W still seen at 3 ticks", d)
	}
	none(t, shows, "after the seek forward")

	b.Seek(0)
	if d := see(t, shows); d != (drawn{0, 0, 0}) {
		t.Fatalf("a seek to 0: %+v", d)
	}
	none(t, shows, "after the seek to 0")
	b.Seek(4)
	if d := see(t, shows); d != (drawn{4, 4, 3}) {
		t.Fatalf("a seek to tick 4 after one to 0: %+v, want the record's 4 ticks", d)
	}

	// Stop while held ends the program for good.
	b.Stop()
	select {
	case <-done:
	case <-time.After(5 * time.Second):
		t.Fatal("Stop during a hold did not end the program")
	}
	none(t, shows, "after Stop")
}

// Two displays on one clock pass their ticks together: a tick goes to
// both, none while either is paused, and a seek of both draws both at the
// tick sought. One whose program ends leaves the other to go on alone.
func TestClock_DisplaysOnOneClockGoInStep(t *testing.T) {
	ticks := make(chan time.Time, 1)
	clock := newClock(ticks)
	a, g := clock.Browser(newFakeContext(800, 600).value), clock.Browser(newFakeContext(800, 600).value)
	aShows, aDone := countOn(a)
	gShows, gDone := countOn(g)
	both := func(what string, tick, n int) {
		t.Helper()
		if da, dg := see(t, aShows), see(t, gShows); da.tick != tick || da.n != n || dg.tick != tick || dg.n != n {
			t.Fatalf("%s: drew %+v and %+v, want both at tick %d", what, da, dg, tick)
		}
	}
	both("the first frames", 0, 0)
	for tick := 1; tick <= 3; tick++ {
		armed(t, clock)
		ticks <- fresh()
		both("a tick", tick, tick)
	}

	// One paused holds both.
	a.Pause()
	ticks <- fresh()
	ticks <- fresh()
	none(t, aShows, "a paused display")
	none(t, gShows, "the display beside a paused one")
	// The second tick may still wait in the channel.
	select {
	case <-ticks:
	default:
	}
	a.Resume()
	armed(t, clock)
	ticks <- fresh()
	both("after the pause", 4, 4)

	// A seek of both, back and then forward.
	a.Seek(2)
	g.Seek(2)
	both("a seek back", 2, 2)
	a.Seek(6)
	g.Seek(6)
	both("a seek forward", 6, 6)
	ticks <- fresh()
	none(t, aShows, "held after the seeks")
	none(t, gShows, "held after the seeks")
	// Neither took the tick sent while both were held.
	<-ticks
	a.Resume()
	g.Resume()
	armed(t, clock)
	ticks <- fresh()
	both("after the seeks", 7, 7)

	g.Stop()
	<-gDone
	armed(t, clock)
	ticks <- fresh()
	if d := see(t, aShows); d.tick != 8 {
		t.Fatalf("alone on the clock: %+v, want tick 8", d)
	}
	a.Stop()
	<-aDone
}

// A display that follows another on its clock answers, at each tick, the
// input the lead answers then, and never its own keys: live, in a seek's
// replay, and after a live tick replaced the record from a seek back. A
// quiet display answers nothing held through its quiet ticks, live and
// after a seek back into them, and the key still held after them. A lead
// that has left the clock leaves its follower with nothing held.
func TestClock_AFollowerAnswersItsLeadsInput(t *testing.T) {
	ticks := make(chan time.Time, 1)
	clock := newClock(ticks)
	lead, g := clock.Browser(newFakeContext(800, 600).value), clock.Browser(newFakeContext(800, 600).value)
	g.Follow(lead)
	lead.Quiet(2)
	aShows, aDone := countOn(lead)
	gShows, gDone := countOn(g)
	both := func(what string, want drawn) {
		t.Helper()
		if da, dg := see(t, aShows), see(t, gShows); da != want || dg != want {
			t.Fatalf("%s: drew %+v and %+v, want both %+v", what, da, dg, want)
		}
	}
	tick := func(what string, want drawn) {
		t.Helper()
		armed(t, clock)
		ticks <- fresh()
		both(what, want)
	}
	both("the first frames", drawn{0, 0, 0})
	// W held on the lead from the start, and on the follower, whose own
	// keys count for nothing.
	lead.Key("KeyW", true)
	g.Key("KeyW", true)
	tick("quiet tick 1", drawn{1, 1, 0})
	tick("quiet tick 2", drawn{2, 2, 0})
	tick("tick 3, W still held", drawn{3, 3, 1})
	lead.Key("KeyW", false)
	tick("tick 4, W let go", drawn{4, 4, 1})
	lead.Key("KeyW", true)
	tick("tick 5, W held", drawn{5, 5, 2})

	// Back to tick 4: both replay the lead's record.
	lead.Seek(4)
	g.Seek(4)
	both("a seek back to 4", drawn{4, 4, 1})
	// Live from there with W let go, which replaces the record's tick 5.
	lead.Key("KeyW", false)
	lead.Resume()
	g.Resume()
	tick("tick 5 after the seek", drawn{5, 5, 1})
	lead.Seek(1)
	g.Seek(1)
	both("a seek back to 1", drawn{1, 1, 0})
	lead.Seek(5)
	g.Seek(5)
	both("a seek forward to 5 over the new record", drawn{5, 5, 1})

	// Back into the quiet ticks: tick 2 is quiet live too.
	lead.Seek(1)
	g.Seek(1)
	both("a seek back to 1 again", drawn{1, 1, 0})
	lead.Resume()
	g.Resume()
	lead.Key("KeyW", true)
	tick("quiet tick 2 after the seek", drawn{2, 2, 0})
	tick("tick 3 after the seek", drawn{3, 3, 1})

	// The lead stops: the follower, alone, answers nothing held.
	lead.Stop()
	<-aDone
	armed(t, clock)
	ticks <- fresh()
	if d := see(t, gShows); d != (drawn{4, 4, 1}) {
		t.Fatalf("the follower alone: %+v, want tick 4 with W still seen at 1 tick", d)
	}
	g.Stop()
	<-gDone
}
