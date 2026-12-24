package vmhost_test

import (
	"bytes"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/vmhost"
)

// An assertion in a `concurrent` block returns Err(AssertionFailure) from the
// function around the block, as `try` does, and in a test body fails the test
// (spec §17). Either way the block's in-flight tasks are canceled first. The
// slow task would sleep five seconds and print; it is canceled, so neither
// happens.
func TestTest_AnAssertionInAConcurrentBlockIsTheFunctions(t *testing.T) {
	p, err := vmhost.Load(writeProgram(t, `import std::actors.{Actor}
import std::assertions.{AssertionFailure}
import std::duration.{Duration}
import std::io
import std::tasks.{Task}
import std::timer

fn slow() -> Int
  timer.sleep(Duration.seconds(5))
  io.print("slow finished")
  7
end

fn checked() -> Result<Int, AssertionFailure>
  n = concurrent scope
    s = Task.spawn(scope, fn -> slow())
    t = Task.spawn(scope, fn -> 1)
    x = Task.await(t)
    assert x == 2
    x + Task.await(s)
  end
  io.print("after the block")
  Ok(n)
end

test "the function's value is the failure"
  refute checked()
end

test "an assertion in a test's block fails the case"
  _n = concurrent scope
    s = Task.spawn(scope, fn -> slow())
    t = Task.spawn(scope, fn -> 1)
    x = Task.await(t)
    assert x == 2
    x + Task.await(s)
  end
  io.print("after the block")
end

test "a failed assertion closes the block's actors as its end does"
  concurrent scope
    _ = Actor.new(scope, 0, on_stop: fn n -> io.print("stopped at ${n}"))
    x = 1
    assert x == 2
  end
end

test "a failed try closes them too"
  concurrent scope
    _ = Actor.new(scope, 1, on_stop: fn n -> io.print("stopped at ${n}"))
    failed: Result<Int, String> = Err("no")
    n = try failed
    assert n == 1
  end
end

test "a passing assertion continues the block"
  v = concurrent scope
    t = Task.spawn(scope, fn -> 2)
    x = Task.await(t)
    assert x == 2
    x + 1
  end
  assert v == 3
end
`))
	if err != nil {
		t.Fatal(err)
	}
	var out bytes.Buffer
	start := time.Now()
	cases := p.Cases(&out, vmhost.TestOptions{})
	if elapsed := time.Since(start); elapsed > 4*time.Second {
		t.Fatalf("the cases took %s: the slow task was not canceled", elapsed)
	}
	if len(cases) != 5 {
		t.Fatalf("%d cases, want 5: %+v", len(cases), cases)
	}
	var printed strings.Builder
	for i, c := range cases {
		printed.WriteString(c.Output)
		if c.Blocked != nil {
			t.Fatalf("case %q is blocked: %v", c.Name, c.Blocked)
		}
		if fails := i >= 1 && i <= 3; (c.Err != nil) != fails {
			t.Fatalf("case %q: err %v, want failing=%v", c.Name, c.Err, fails)
		}
	}
	if !strings.Contains(cases[1].Err.Error(), "line 35: assertion failed") {
		t.Fatalf("the failing case reports %q", cases[1].Err)
	}
	if want := "stopped at 0\nstopped at 1\n"; printed.String() != want {
		t.Fatalf("got %q, want %q: the canceled task ran to completion, what follows a block ran, or an actor did not stop", printed.String(), want)
	}
}
