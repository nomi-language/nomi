package irbuild

import (
	"os"
	"path/filepath"
	"testing"
)

// A type that reaches itself through a function's signature is decided once.
// irFuncFieldKind decided a signature's enum, prelude wrapper or list with
// the stack-less irCallOperandKind, which restarted the retention walk at the
// enum it was deciding, so each of these programs overflowed the Go stack
// while the builder lowered it. Such a part is now decided with the walk's
// stack (irRecursiveFieldKind).
func TestRecursiveFuncSignature_RunsOnTheVM(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	cases := []struct{ name, src, want string }{
		{
			// A variant's payload is a function over its own enum: the smallest form.
			name: "payload",
			src: `enum Msg
    Ask (Msg) -> Int
    Stop
end

fn score(m: Msg) -> Int
    if m is .Stop then 1 else 2
end

fn ask(m: Msg) -> Int
    case m
        .Ask(f) -> f(Msg.Stop) + f(m)
        .Stop   -> 0
    end
end

fn main()
    dbg ask(Msg.Ask(score))
    dbg ask(Msg.Stop)
end
`,
			want: `dbg line 18: ask(Msg.Ask(score)) = 3
dbg line 19: ask(Msg.Stop) = 0
`,
		},
		{
			// A generic struct's function field over its parameter, held in a variant of the enum that is the argument, as std/actors' Reply<Msg> is.
			name: "generic",
			src: `struct Back<T>
    give: (T) -> Int
end

enum Msg
    Ask Back<Msg>
    Stop
end

fn score(m: Msg) -> Int
    if m is .Stop then 1 else 2
end

fn ask(m: Msg) -> Int
    case m
        .Ask(back) -> back.give(Msg.Stop) + back.give(m)
        .Stop      -> 0
    end
end

fn main()
    dbg ask(Msg.Ask(Back{give: score}))
end
`,
			want: `dbg line 22: ask(Msg.Ask(Back{give: score})) = 3
`,
		},
		{
			// The function field is held in an Option.
			name: "option",
			src: `struct Back<T>
    give: Option<(T) -> Int>
end

enum Msg
    Ask Back<Msg>
    Stop
end

fn score(m: Msg) -> Int
    if m is .Stop then 1 else 2
end

fn ask(m: Msg) -> Int
    case m
        .Ask(Back{give: Some(give)}) -> give(m)
        _                            -> 0
    end
end

fn main()
    dbg ask(Msg.Ask(Back{give: Some(score)}))
    dbg ask(Msg.Stop)
end
`,
			want: `dbg line 22: ask(Msg.Ask(Back{give: Some(score)})) = 2
dbg line 23: ask(Msg.Stop) = 0
`,
		},
		{
			// The function takes a tuple that holds the enum.
			name: "tuple",
			src: `struct Back<T>
    give: ((T, Int)) -> Int
end

enum Msg
    Ask Back<Msg>
    Stop
end

fn score(pair: (Msg, Int)) -> Int
    (m, n) = pair
    if m is .Stop then n else -n
end

fn ask(m: Msg) -> Int
    case m
        .Ask(back) -> back.give((Msg.Stop, 5)) + back.give((m, 1))
        .Stop      -> 0
    end
end

fn main()
    dbg ask(Msg.Ask(Back{give: score}))
end
`,
			want: `dbg line 23: ask(Msg.Ask(Back{give: score})) = 4
`,
		},
		{
			// A struct's function returns an Option of the enum that carries the struct.
			name: "result",
			src: `struct Make
    make: (Int) -> Option<Msg>
end

enum Msg
    Ask Make
    Stop
end

fn stop(n: Int) -> Option<Msg>
    if n == 0 then Some(Msg.Stop) else None
end

fn run(m: Msg, n: Int) -> String
    case m
        .Ask(make) -> Debug.inspect(make.make(n))
        .Stop      -> "stopped"
    end
end

fn main()
    dbg run(Msg.Ask(Make{make: stop}), 0)
    dbg run(Msg.Ask(Make{make: stop}), 1)
end
`,
			want: `dbg line 22: run(Msg.Ask(Make{make: stop}), 0) = "Some(Stop)"
dbg line 23: run(Msg.Ask(Make{make: stop}), 1) = "None"
`,
		},
		{
			// Two enums each carry a function over the other.
			name: "mutual",
			src: `struct Back<T>
    give: (T) -> Int
end

enum Ping
    Ask Back<Pong>
    Done
end

enum Pong
    Answer Back<Ping>
    Over
end

fn on_pong(p: Pong) -> Int
    case p
        .Answer(back) -> back.give(Ping.Done)
        .Over         -> 3
    end
end

fn on_ping(p: Ping) -> Int
    if p is .Done then 10 else 20
end

fn main()
    ping = Ping.Ask(Back{give: on_pong})

    dbg case ping
        .Ask(back) -> back.give(Pong.Answer(Back{give: on_ping})) + back.give(Pong.Over)
        .Done      -> 0
    end
end
`,
			want: `dbg line 29:
  case ping
      .Ask(back) -> back.give(Pong.Answer(Back{give: on_ping})) + back.give(Pong.Over)
      .Done      -> 0
  end
  = 13
`,
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			path := filepath.Join(t.TempDir(), "main.nomi")
			if err := os.WriteFile(path, []byte(c.src), 0600); err != nil {
				t.Fatal(err)
			}
			if _, err := Analyze(path); err != nil {
				t.Fatalf("the front end rejects this, so nothing below is tested: %v", err)
			}
			got := vmReference(path)
			if got.stdout+got.stderr != c.want || got.exit != 0 {
				t.Fatalf("VM run (exit %d):\n--- stdout ---\n%s--- stderr ---\n%s--- want ---\n%s", got.exit, got.stdout, got.stderr, c.want)
			}
		})
	}
}
