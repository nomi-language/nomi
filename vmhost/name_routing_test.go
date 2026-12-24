package vmhost_test

import "testing"

// A call means the same whether its last argument is `5` or a name that
// holds 5, though the callee's last parameter takes a function: a name that
// cannot be a function fills the slot it is written in, and one that can
// goes to the last parameter past the default before it.
func TestRun_ANameThatCannotBeAFunctionStaysInItsSlot(t *testing.T) {
	const src = `import std::io

struct App
    count: Int
    step: (Int) -> Int
end

struct Holder
    visits: Int
    name: String
end

once base = 7

fn boot(_: Startup) -> Result<App, String>
    Ok(App{count: 3, step: double})
end

fn main()
    start = 5
    io.print(Display.to_string(make(1, start)))
    io.print(Display.to_string(make(1, 6)))
    io.print(Display.to_string(make(1, base)))
    io.print(Display.to_string(make(1, App.count)))
    io.print(Display.to_string(of_parameter(8)))
    io.print(Display.to_string(1 |> make(start)))
    h = Holder{visits: 9, name: "a"}
    io.print(Display.to_string({..h, visits: make(1, old)}.visits))
    f = fn x: Int -> x * 2
    io.print(Display.to_string(apply(5, f)))
    io.print(Display.to_string(apply(6, double)))
    io.print(Display.to_string(apply(7, App.step)))
    g = double
    io.print(Display.to_string(keep(1, g)))
end

fn of_parameter(n: Int) -> Int
    make(1, n)
end

fn double(n: Int) -> Int
    n * 2
end

fn apply(x: Int, factor: Int = 1, f: (Int) -> Int) -> Int
    f(x * factor)
end

fn keep<T>(_id: T, other: Int = 10, f: (Int) -> Int = fn n -> n) -> Int
    f(other)
end

fn make<T>(id: Int, state: T, on_stop: (T) -> Unit = fn _ -> Unit) -> T
    on_stop(state)
    if id > 0 then state else state
end
`
	out, err := runVM(t, src)
	if err != nil {
		t.Fatalf("the program does not run: %v", err)
	}
	if want := "5\n6\n7\n3\n8\n5\n9\n10\n12\n14\n20\n"; out != want {
		t.Fatalf("got:\n%swant:\n%s", out, want)
	}
}
