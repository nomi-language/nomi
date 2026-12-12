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

subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

subtype Even Int
    when fn n -> Int.remainder(n, 2) == 0
end

subtype EvenPort Even and Port end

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
    case Even.option_from(n)
        Some(even) -> if even >= 1 and even <= 65535 then open(even) else "out of range"
        None       -> "odd"
    end
end

fn each(n: Int) -> String
    Some(even) = Even.option_from(n) else return "odd"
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

// Spec §4 *Value ranges*: an argument of a generic call whose expected type
// gives its parameter a subtype converts to it when its range proves the
// rule, so `Some(n)` and `Ok(n)` build an Option and a Result of the
// subtype with no `option_from`, an intersection's member among them.
func TestSubtypeProof_AGenericCallsArgumentRuns(t *testing.T) {
	const src = `import std::io

subtype Port Int
    when fn port -> port >= 1 and port <= 65535
end

subtype Even Int
    when fn n -> Int.remainder(n, 2) == 0
end

fn wrap<T>(value: T) -> List<T>
    [value]
end

fn port(n: Int) -> Option<Port>
    if n < 1 or n > 65535 then return None
    Some(n)
end

fn checked(n: Int) -> Result<Port, String>
    if n < 1 or n > 65535 then return Err("${n} is out of range")
    Ok(n)
end

fn ports(n: Int) -> List<Port>
    if n < 1 or n > 65535 then return []
    wrap(n)
end

fn even_port(even: Even) -> Option<Even and Port>
    if even < 1 or even > 65535 then return None
    Some(even)
end

fn main()
    io.print("${port(8080)} ${port(0)}")
    io.print("${checked(443)} ${checked(-1)}")
    io.print("${ports(22)} ${ports(70000)}")
    io.print("${even_port(Even(80))} ${even_port(Even(0))}")
end
`
	const want = "Some(8080) None\nOk(443) Err(-1 is out of range)\n[22] []\nSome(80) None\n"
	if got := runSourceOutput(t, src); got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}
