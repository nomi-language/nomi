package vmhost_test

import "testing"

// Spec §4 *Intersections of subtypes*: a value converts into `A and B`
// when it converts to every member, each as it would alone. `even` is an
// Even by its type and a Port by the range its check proves, so it passes
// where `Even and Port` is expected, and where the declared subtype of
// both is. A subtype is its base at run time, so the program runs as
// written.
func TestSubtypeIntersection_ACheckedValueRuns(t *testing.T) {
	const src = `import std::io

subtype Port Int when fn p -> p >= 1 and p <= 65535

subtype Even Int when fn n -> n % 2 == 0

subtype EvenPort Even and Port

fn open(port: Even and Port) -> String
    "even port ${port}"
end

fn named(port: EvenPort) -> String
    "named ${port}"
end

fn listen(port: Port) -> String
    "port ${port}"
end

fn checked(n: Int) -> String
    case Even.try_from(n)
        Some(even) -> if even >= 1 and even <= 65535 then open(even) else "out of range"
        None       -> "odd"
    end
end

fn each(n: Int) -> String
    Some(even) = Even.try_from(n) else return "odd"
    if even < 1 or even > 65535 then return "out of range"
    "${listen(even)}, ${named(even)}"
end

fn main()
    io.print(checked(8080))
    io.print(checked(70000))
    io.print(checked(81))
    io.print(each(8080))
    io.print(each(0))
end
`
	const want = "even port 8080\nout of range\nodd\nport 8080, named 8080\nout of range\n"
	if got := runSourceOutput(t, src); got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}
