//go:build js && wasm

package stdcanvas

import (
	"sync"
	"syscall/js"
	"time"
)

// tickEvery is the time between two of a Clock's ticks: 60 a second.
const tickEvery = time.Second / 60

// Clock is the ticks one or more displays pass together (package doc,
// "Pictures in step"). A tick goes to every display on the clock at once,
// when each of them waits for it and none is paused, so their programs
// see the same count of ticks. A tick due before the last of them came to
// wait, or before the last pause ended, is dropped, so a slow frame waits
// for the tick after it rather than running behind.
type Clock struct {
	ticks <-chan time.Time
	// ticker is what ticks comes from, or nil for ticks a test sends. It
	// stops while a display on the clock is paused.
	ticker *time.Ticker

	mu sync.Mutex
	// members is how many displays are on the clock and have not left it
	// (leave), ready how many of them wait for the next tick, and held how
	// many are paused.
	members, ready, held int
	// armed is set while every member waits and none is paused, and since
	// is when that began.
	armed bool
	since time.Time
	// round is closed, and replaced, when a tick goes to the members.
	round chan struct{}
}

// NewClock is a clock that ticks 60 times a second.
func NewClock() *Clock {
	ticker := time.NewTicker(tickEvery)
	c := newClock(ticker.C)
	c.ticker = ticker
	return c
}

// newClock is a clock whose ticks come from ticks.
func newClock(ticks <-chan time.Time) *Clock {
	return &Clock{ticks: ticks, round: make(chan struct{})}
}

// Browser is a display on the clock drawing on ctx, a
// CanvasRenderingContext2D or an OffscreenCanvasRenderingContext2D.
func (c *Clock) Browser(ctx js.Value) *Browser {
	c.mu.Lock()
	c.members++
	c.arm()
	c.mu.Unlock()
	return &Browser{ctx: ctx, clock: c, wake: make(chan struct{}), held: map[string]bool{}, struck: map[string]bool{}}
}

// arm notes when every member has come to wait with none paused. c.mu is
// held.
func (c *Clock) arm() {
	ready := c.members > 0 && c.ready == c.members && c.held == 0
	if ready && !c.armed {
		c.since = time.Now()
	}
	c.armed = ready
}

// next waits for the clock's next tick and answers true when it comes, or
// false when wake is closed first.
func (c *Clock) next(wake <-chan struct{}) bool {
	c.mu.Lock()
	c.ready++
	c.arm()
	round := c.round
	c.mu.Unlock()
	for {
		select {
		case <-round:
			return true
		case at := <-c.ticks:
			c.mu.Lock()
			if c.round == round && c.armed && !at.Before(c.since) {
				c.ready = 0
				c.armed = false
				close(c.round)
				c.round = make(chan struct{})
			}
			c.mu.Unlock()
		case <-wake:
			c.mu.Lock()
			defer c.mu.Unlock()
			if c.round != round {
				return true
			}
			c.ready--
			c.arm()
			return false
		}
	}
}

// hold counts a member's pause, and stops the ticks.
func (c *Clock) hold() {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.held++
	c.arm()
	if c.held == 1 && c.ticker != nil {
		c.ticker.Stop()
	}
}

// unhold counts a member's pause ending, and starts the ticks again when
// no member is paused.
func (c *Clock) unhold() {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.held--
	c.arm()
	if c.held == 0 && c.members > 0 && c.ticker != nil {
		c.ticker.Reset(tickEvery)
	}
}

// leave takes a member off the clock, whose program has ended or been
// stopped, so the others pass their ticks without it. The ticks stop
// with the last member.
func (c *Clock) leave() {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.members--
	c.arm()
	if c.members == 0 && c.ticker != nil {
		c.ticker.Stop()
	}
}
