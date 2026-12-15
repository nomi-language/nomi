package vmhost_test

import "testing"

// A subtype's pattern, `Port(n)`, matches the value itself, since a
// subtype's value is its base's (spec §4 *Subtypes*), in every position a
// pattern takes: a `case` arm, a payload nested in a variant pattern, a
// binding with an `else`, a pattern `if` and an `is` test, with a name, a
// `_` or a literal inside it.
func TestSubtypePattern_RunsInEveryPosition(t *testing.T) {
	got := runSourceOutput(t, `import std::io

subtype Port Int
    when fn port -> port >= 1 and port <= 65535
end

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

fn port?(m: Option<Port>) -> Bool
    m is Some(Port(_))
end

fn http?(m: Option<Port>) -> Bool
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
    io.inspect(port?(Some(Port(84))))
    io.inspect(port?(None))
    io.inspect(http?(Some(Port(80))))
    io.inspect(http?(Some(Port(85))))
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
// the subtype's `option_from` each time the pattern is tested, a value that
// passes is bound as the subtype, and one that fails goes to the next arm,
// the `else` or the false branch. The rule here is a named function, a
// lambda, a generic subtype's and a std subtype's, in a `case`, nested in a
// variant, in a binding with `else`, a pattern `if`, an `is` test, an `or`
// and under a guard.
func TestSubtypePattern_TestsItsRuleWhenItRuns(t *testing.T) {
	got := runSourceOutput(t, `import std::io

fn even?(n: Int) -> Bool
    Int.remainder(n, 2) == 0
end

subtype Even Int
    when even?
end

subtype Port Int
    when fn port -> port >= 1 and port <= 65535
end

subtype Short<T> List<T>
    when fn xs -> List.length(xs) < 3
end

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
    io.inspect([1, 2, 3, 4] |> Iter.filter(fn x -> x is Even(_)) |> Iter.to_list())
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

// `S(p)` binds p as the value's type met with S, so what it binds is used as
// the subtype with no second check: over a value that is an S already, over
// a subtype below S, nested in itself, over another subtype of the base,
// over the base, for a generic subtype and a std collection subtype, with a
// literal inside, for a std numeric subtype whose operations keep its range,
// and for a subtype of a tuple taken apart by the flat form.
func TestSubtypePattern_BindsTheSubtypeOverEveryValue(t *testing.T) {
	got := runSourceOutput(t, `import std::io

subtype Even Int
    when fn n -> Int.remainder(n, 2) == 0
end

subtype Port Int
    when fn port -> port >= 1 and port <= 65535
end

subtype Short<T> List<T>
    when fn xs -> List.length(xs) < 3
end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

fn half(n: Even) -> Int
    n / 2
end

fn open(port: Even and Port) -> String
    "open ${port}"
end

fn pos(n: PositiveInt) -> Int
    n
end

fn short(xs: Short<Int>) -> Int
    List.length(xs)
end

fn first(xs: NonEmptyList<Int>) -> Int
    NonEmptyList.first(xs)
end

fn over_itself(even: Even) -> Int
    Even(k) = even
    half(k)
end

fn below(p: PositiveInt) -> Int
    NonZeroInt(k) = p
    pos(k)
end

fn nested(even: Even) -> Int
    Even(Even(k)) = even
    half(k)
end

fn another(even: Even) -> String
    if Port(both) = even then open(both) else "closed"
end

fn base(n: Int) -> Int
    if Even(e) = n then half(e) else -1
end

fn generic(xs: List<Int>) -> Int
    Short(ys) = xs else return -1
    Short(zs) = ys
    short(zs)
end

fn std_generic(xs: NonEmptyList<Int>) -> Int
    NonEmptyList(ys) = xs
    first(ys)
end

fn literal(p: Port) -> String
    case p
        Port(80)  -> "http"
        Port(443) -> "https"
        Port(q)   -> "port ${q}"
    end
end

fn numeric(p: PositiveInt) -> PositiveInt
    PositiveInt(k) = p
    k + 1
end

fn parameter(Even(k): Even) -> Int
    half(k)
end

fn flat(a: Asc) -> Int
    Asc(lo, hi) = a
    hi - lo
end

fn flat_case(a: Asc) -> String
    case a
        Asc(0, hi) -> "from zero to ${hi}"
        Asc(lo, _) -> "from ${lo}"
    end
end

fn main()
    io.inspect(over_itself(Even(10)))
    io.inspect(below(7))
    io.inspect(nested(Even(8)))
    io.inspect(another(Even(8080)))
    io.inspect(another(Even(0)))
    io.inspect(base(6))
    io.inspect(base(7))
    io.inspect(generic([1, 2]))
    io.inspect(generic([1, 2, 3]))
    io.inspect(std_generic([4, 5]))
    io.inspect(literal(Port(80)))
    io.inspect(literal(Port(8080)))
    io.inspect(numeric(1))
    io.inspect(parameter(Even(12)))
    io.inspect(flat(Asc((2, 9))))
    io.inspect(flat_case(Asc((0, 3))))
    io.inspect(flat_case(Asc((1, 3))))
end
`)
	want := `5
7
4
"open 8080"
"closed"
3
-1
2
-1
4
"http"
"port 8080"
2
6
7
"from zero to 3"
"from 1"
`
	if got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}
