package vmhost_test

import (
	"context"
	"fmt"
	"sync/atomic"
	"testing"
	"testing/synctest"
	"time"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/vmhost"
)

// These tests hold `timer.with_timeout` and the first result of an
// unordered `Task.spawn_all` to the body that returned: a body that returned
// answers its value however its end and the timer's interleave, a body
// stopped before it returned answers the timeout, and the first result is
// one contender's value.

// finishAnyway answers `finish_anyway()`: it waits until its task is
// canceled, as an operation that has started and cannot be called off, and
// then returns 42. finished counts the calls that returned, and noted the
// calls of `note()`.
type finishAnyway struct{ finished, noted atomic.Int64 }

func (f *finishAnyway) table(*hostadapt.Env) (map[string]hostadapt.Func, error) {
	return map[string]hostadapt.Func{
		"finish_anyway": func(fr *rt.Frame, _ []rt.Value) (rt.Value, error) {
			<-fr.Context().Done()
			f.finished.Add(1)
			return int64(42), nil
		},
		"note": func(*rt.Frame, []rt.Value) (rt.Value, error) {
			f.noted.Add(1)
			return rt.Unit{}, nil
		},
		// sleep_through(ms) sleeps ms on the Go clock, which no
		// cancellation shortens, and returns ms.
		"sleep_through": func(_ *rt.Frame, args []rt.Value) (rt.Value, error) {
			time.Sleep(time.Duration(args[0].(int64)) * time.Millisecond)
			return args[0], nil
		},
	}, nil
}

const withinRaceProgram = `import
    std::actors.{self, Actor}
    std::actors.Turn.Ready
    std::duration.Duration
    std::tasks.Task
    std::timer.{self, TimedOut}
end

host fn finish_anyway() -> Int

host fn note() -> Unit

host fn sleep_through(ms: Int) -> Int

fn main() end

fn answer(result: Result<Int, TimedOut>) -> String
    case result
        Ok(n)  -> "returned ${n}"
        Err(_) -> "timed out"
    end
end

// The timer ends first and the caller cancels the body, which returns
// after its cancel: the body returned, so its value is the answer.
pub fn within_returns_after_its_cancel() -> String
    answer(timer.with_timeout(Duration.milliseconds(1), fn -> finish_anyway()))
end

// The body returns at the instant the wait runs out.
pub fn within_returns_at_the_deadline(rounds: Int) -> String
    1..=rounds
    |> Iter.map(fn _ -> answer(timer.with_timeout(Duration.milliseconds(10), fn -> sleep_through(10))))
    |> Iter.reject(fn x -> x == "returned 10")
    |> Iter.to_list()
    |> List.first()
    |> Option.with_default("every round returned")
end

// The body is stopped in its sleep, before it returns: the timeout is the
// answer, and the body's deferred call ran.
pub fn within_stops_a_body_before_it_returns() -> String
    answer(timer.with_timeout(Duration.milliseconds(10), fn -> sleeps_with_a_cleanup()))
end

fn sleeps_with_a_cleanup() -> Int
    defer note()
    timer.sleep(Duration.hours(1))
    1
end

// Borrows from a pool that counts what it has lent, answered after delay
// ms. An answer its caller did not read goes back to the pool.
fn borrow(pool: Actor<Int>, delay: Int) -> Result<Int, actors.Error>
    Actor.get_and_update(pool, on_undelivered: fn lent, _ -> lent - 1, fn lent ->
        timer.sleep(Duration.milliseconds(delay))
        Ready((lent + 1, lent + 1))
    end)
end

// Borrows from pool within 10 ms, the answer coming after delay ms, and
// gives back what it got. Answers whether it got one.
fn borrow_within?(pool: Actor<Int>, delay: Int) -> Bool
    case timer.with_timeout(Duration.milliseconds(10), fn -> borrow(pool, delay))
        Ok(Ok(_)) ->
            _ = Actor.send(pool, fn lent -> lent - 1)
            True

        _ ->
            False
    end
end

// Borrows within 10 ms rounds times each with an answer that comes before
// the wait runs out, as it runs out and after: what the pool has lent at
// the end, and how many borrows got an answer.
pub fn pool_after_borrows_within(rounds: Int) -> (Int, Int)
    concurrent scope
        pool = Actor.new(scope, 0)

        borrowed =
            1..=(rounds * 3)
            |> Iter.map(fn i -> borrow_within?(pool, 9 + Int.remainder(i, 3)))
            |> Iter.filter(fn x -> x)
            |> Iter.count()

        (must Actor.get(pool, fn lent -> Ready(lent)), borrowed)
    end
end

// Runs every body at once and answers the first value.
fn first(bodies: List<() -> Int>) -> Int
    bodies
    |> Task.spawn_all(fn body -> body(), max_running: 4, ordered: False)
    |> must Iter.first()
end

// The quick contender wins, and the other, which returns after its cancel,
// is waited for and loses.
pub fn race_with_a_contender_past_its_cancel() -> Int
    first([fn -> finish_anyway(), fn -> 7])
end

// Contenders that all return at once: one of their values, every round.
pub fn race_of_contenders_returning_together(rounds: Int) -> Int
    1..=rounds
    |> Iter.map(fn _ -> first([fn -> 1, fn -> 2, fn -> 3, fn -> 4]))
    |> Iter.reject(fn n -> n >= 1 and n <= 4)
    |> Iter.count()
end
`

func loadWithinRace(t *testing.T) (*vmhost.Program, *finishAnyway) {
	t.Helper()
	f := &finishAnyway{}
	p, err := vmhost.LoadSource("main", withinRaceProgram, vmhost.WithHosts(f.table))
	if err != nil {
		t.Fatal(err)
	}
	return p, f
}

// The timer's end is received first, and the body, canceled then, returns
// after its cancel: the body returned, so within answers its value.
func TestWithin_ABodyThatReturnsAfterItsCancelAnswersItsValue(t *testing.T) {
	p, f := loadWithinRace(t)
	got, err := p.Call(context.Background(), "within_returns_after_its_cancel")
	if err != nil {
		t.Fatal(err)
	}
	if text := rt.DisplayText(got); text != "returned 42" {
		t.Errorf("within_returns_after_its_cancel() = %s, want returned 42", text)
	}
	if n := f.finished.Load(); n != 1 {
		t.Errorf("finish_anyway returned %d times, want 1", n)
	}
}

// A body that returns at the instant its wait runs out answers its value,
// whichever of the two ends is received first.
func TestWithin_ABodyReturningAtTheDeadlineAnswersItsValue(t *testing.T) {
	p, _ := loadWithinRace(t)
	synctest.Test(t, func(t *testing.T) {
		got, err := p.Call(context.Background(), "within_returns_at_the_deadline", 200)
		if err != nil {
			t.Fatal(err)
		}
		if text := rt.DisplayText(got); text != "every round returned" {
			t.Errorf("a round answered %s, want the body's value", text)
		}
	})
}

// A body stopped before it returns answers the timeout, and its deferred
// calls ran.
func TestWithin_ABodyStoppedBeforeItReturnsTimesOut(t *testing.T) {
	p, f := loadWithinRace(t)
	got, err := p.Call(context.Background(), "within_stops_a_body_before_it_returns")
	if err != nil {
		t.Fatal(err)
	}
	if text := rt.DisplayText(got); text != "timed out" {
		t.Errorf("within_stops_a_body_before_it_returns() = %s, want timed out", text)
	}
	if n := f.noted.Load(); n != 1 {
		t.Errorf("the stopped body's deferred call ran %d times, want 1", n)
	}
}

// A call with `on_undelivered` inside within, its answer coming before
// the wait runs out, as it runs out and after: every answer the pool sent
// is either returned by within or handed back, so the pool has lent
// nothing at the end. The answers that come as the wait runs out are
// received in either order across the rounds.
func TestWithin_AnActorCallsAnswerIsReturnedOrHandedBack(t *testing.T) {
	p, _ := loadWithinRace(t)
	const rounds = 100
	synctest.Test(t, func(t *testing.T) {
		got, err := p.Call(context.Background(), "pool_after_borrows_within", rounds)
		if err != nil {
			t.Fatal(err)
		}
		text := rt.DisplayText(got)
		var lent, borrowed int
		if _, err := fmt.Sscanf(text, "(%d, %d)", &lent, &borrowed); err != nil {
			t.Fatalf("pool_after_borrows_within = %s: %v", text, err)
		}
		t.Logf("%d of %d borrows got an answer", borrowed, 3*rounds)
		if lent != 0 {
			t.Errorf("the pool has %d lent after every borrow gave back what it got, want 0", lent)
		}
		// The answers after 9 ms always arrive and those after 11 ms never;
		// those after 10 ms arrive or not.
		if borrowed < rounds || borrowed > 2*rounds {
			t.Errorf("%d borrows got an answer, want between %d and %d", borrowed, rounds, 2*rounds)
		}
	})
}

// A race answers its quick contender, and waits for the other, which
// returns after its cancel, before it returns.
func TestRace_AContenderPastItsCancelLosesAndIsWaitedFor(t *testing.T) {
	p, f := loadWithinRace(t)
	got, err := p.Call(context.Background(), "race_with_a_contender_past_its_cancel")
	if err != nil {
		t.Fatal(err)
	}
	if text := rt.DisplayText(got); text != "7" {
		t.Errorf("race = %s, want 7", text)
	}
	if n := f.finished.Load(); n != 1 {
		t.Errorf("the losing contender returned %d times before the race did, want 1", n)
	}
}

// Contenders that return together: every round answers one of their values.
func TestRace_ContendersReturningTogetherAnswerOneOfThem(t *testing.T) {
	p, _ := loadWithinRace(t)
	got, err := p.Call(context.Background(), "race_of_contenders_returning_together", 500)
	if err != nil {
		t.Fatal(err)
	}
	if text := rt.DisplayText(got); text != "0" {
		t.Errorf("%s rounds answered no contender's value", text)
	}
}
