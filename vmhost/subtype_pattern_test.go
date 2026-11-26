package vmhost_test

import "testing"

// A subtype's pattern, `Port(n)`, matches the value itself, since a
// subtype's value is its base's (spec §4 *Subtypes*), in every position a
// pattern takes: a `case` arm, a payload nested in a variant pattern, a
// binding with an `else`, a pattern `if` and an `is` test, with a name, a
// `_` or a literal inside it.
func TestSubtypePattern_RunsInEveryPosition(t *testing.T) {
	got := runSourceOutput(t, `import std::io

subtype Port Int when fn port -> port >= 1 and port <= 65535

fn arm(p: Port) -> Int
    case p
        Port(80) -> 0
        Port(q) -> q + 1
    end
end

fn whole(p: Port) -> Int
    case p
        Port(q) -> q
    end
end

fn nested(m: Option<Port>) -> Int
    Some(Port(n)) = m else return 0
    n
end

fn pattern_if(m: Option<Port>) -> Int
    if Some(Port(n)) = m then
        n
    else
        -1
    end
end

fn nested_arm(m: Option<Port>) -> String
    case m
        Some(Port(443)) -> "https"
        Some(Port(n)) -> "port ${n}"
        None -> "none"
    end
end

fn is_port(m: Option<Port>) -> Bool
    m is Some(Port(_))
end

fn is_http(m: Option<Port>) -> Bool
    m is Some(Port(80))
end

fn main()
    io.inspect(arm(Port(80)))
    io.inspect(arm(Port(8080)))
    io.inspect(whole(Port(22)))
    io.inspect(nested(Some(Port(81))))
    io.inspect(nested(None))
    io.inspect(pattern_if(Some(Port(82))))
    io.inspect(pattern_if(None))
    io.inspect(nested_arm(Some(Port(443))))
    io.inspect(nested_arm(Some(Port(83))))
    io.inspect(nested_arm(None))
    io.inspect(is_port(Some(Port(84))))
    io.inspect(is_port(None))
    io.inspect(is_http(Some(Port(80))))
    io.inspect(is_http(Some(Port(85))))
end
`)
	want := `0
8081
22
81
0
82
-1
"https"
"port 83"
"none"
True
False
True
False
`
	if got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}

// Over a value of its base, or of another subtype of that base, a subtype's
// pattern tests its rule (spec §4 *Subtype patterns*): the rule runs through
// the subtype's `try_from` each time the pattern is tested, a value that
// passes is bound as the subtype, and one that fails goes to the next arm,
// the `else` or the false branch. The rule here is a named function, a
// lambda, a generic subtype's and a std subtype's, in a `case`, nested in a
// variant, in a binding with `else`, a pattern `if`, an `is` test, an `or`
// and under a guard.
func TestSubtypePattern_TestsItsRuleWhenItRuns(t *testing.T) {
	got := runSourceOutput(t, `import std::io

fn is_even(n: Int) -> Bool
    n % 2 == 0
end

subtype Even Int when is_even

subtype Port Int when fn port -> port >= 1 and port <= 65535

subtype Short<T> List<T> when fn xs -> List.length(xs) < 3

fn half(n: Even) -> Int
    n / 2
end

fn open(port: Even and Port) -> String
    "open ${port}"
end

fn halve(n: Int) -> Int
    case n
        Even(e) -> half(e)
        _       -> n
    end
end

fn nested(found: Option<Int>) -> Int
    case found
        Some(Even(e)) -> half(e)
        Some(odd)     -> odd
        None          -> 0
    end
end

fn by_else(n: Int) -> Int
    Even(e) = n else return -1
    half(e) + half(n)
end

fn by_if(xs: List<String>) -> String
    if NonEmptyList(some) = xs then NonEmptyList.first(some) else "none"
end

fn few<T>(xs: List<T>) -> Int
    case xs
        Short(short) -> List.length(short)
        _            -> -1
    end
end

fn serve(n: Int) -> String
    case n
        Even(Port(_) as port)  -> open(port)
        Even(e) when e > 70000 -> "high"
        Even(_) or 7           -> "even or seven"
        _                      -> "closed"
    end
end

fn main()
    io.inspect(halve(10))
    io.inspect(halve(7))
    io.inspect(nested(Some(6)))
    io.inspect(nested(Some(5)))
    io.inspect(nested(None))
    io.inspect(by_else(8))
    io.inspect(by_else(3))
    io.inspect(by_if(["a", "b"]))
    io.inspect(by_if([]))
    io.inspect(few([1, 2]))
    io.inspect(few(["a", "b", "c"]))
    io.inspect(serve(8080))
    io.inspect(serve(70002))
    io.inspect(serve(0))
    io.inspect(serve(7))
    io.inspect(serve(81))
    io.inspect([1, 2, 3, 4] |> Iter.filter(&(&1 is Even(_))) |> Iter.to_list())
end
`)
	want := `5
7
3
5
0
8
-1
"a"
"none"
2
-1
"open 8080"
"high"
"even or seven"
"even or seven"
"closed"
[2, 4]
`
	if got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}
