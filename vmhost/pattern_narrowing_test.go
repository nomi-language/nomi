package vmhost_test

import "testing"

// Spec §4 *Narrowing*: a pattern narrows the binding it is matched against
// wherever it can fail, not only in a `case` arm. `if Pattern = value` has
// the match's facts in its first branch and the failure's in its `else`,
// each `else if` and, when the first branch leaves, the rest of the block;
// `Pattern = value else ...` has the failure's in its `else`, whose arms
// narrow as a `case` arm does, and the match's past it, as `assert Pattern
// = value` does. A narrowed value is its base at run time, so the program
// runs as written: each binding is read where a std non-empty or numeric
// subtype is expected, with no `option_from`.
func TestNarrowing_PatternsOutsideACaseRun(t *testing.T) {
	const src = `import
    std::assertions.AssertionFailure
    std::io
end

fn by_if(words: List<String>) -> String
    if [_, ..] = words then NonEmptyList.max_by(words, String.length) else ""
end

fn by_else(words: List<String>) -> String
    if [] = words then
        ""
    else
        NonEmptyList.max_by(words, String.length)
    end
end

fn by_else_if(words: List<String>, n: Int) -> String
    if [] = words then
        ""
    else if 0 = n then
        NonEmptyList.first(words)
    else
        "${NonEmptyList.max_by(words, String.length)} ${10 / n}"
    end
end

fn past_if(words: List<String>) -> String
    if [] = words then return ""
    NonEmptyList.max_by(words, String.length)
end

fn past_binding(words: List<String>) -> String
    [first, ..] = words else return ""
    "${first} ${NonEmptyList.max_by(words, String.length)}"
end

fn in_else(n: Int) -> Int
    0 = n else return 100 / n
    0
end

fn in_else_body(words: List<String>) -> String
    [] = words else return NonEmptyList.max_by(words, String.length)

    ""
end

fn in_else_arms(words: List<String>) -> String
    [_, _] = words else
        []    -> return ""
        other -> return "${Iter.count(other)} ${NonEmptyList.max_by(words, String.length)}"
    end

    "two"
end

fn past_assert(words: List<String>) -> Result<String, AssertionFailure>
    assert [first, ..] = words
    Ok("${first} ${NonEmptyList.max_by(words, String.length)}")
end

fn main()
    words = String.words("a bcd ef")
    io.print("${by_if(words)} ${by_else(words)} ${past_if(words)}")
    io.print("${by_else_if(words, 0)} ${by_else_if(words, 5)}")
    io.print(past_binding(words))
    io.print("${in_else(0)} ${in_else(7)}")
    io.print("${in_else_body(words)} ${in_else_arms(words)} ${in_else_arms(["x", "y"])}")
    io.print("[${by_if([])}${by_else([])}${by_else_if([], 1)}${past_if([])}${past_binding([])}]")
    io.print("[${in_else_body([])}${in_else_arms([])}]")
    io.print(Result.with_default(past_assert(words), "failed"))
    io.print(Result.with_default(past_assert([]), "failed"))
end
`
	const want = "bcd bcd bcd\na bcd 2\na bcd\n0 14\nbcd 3 bcd two\n[]\n[]\na bcd\nfailed\n"
	if got := runSourceOutput(t, src); got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}

// Spec §4 *Narrowing*: `x is P` narrows the binding `x` as its pattern
// does, in the branches of an `if`, the right operand of `and` and `or`,
// under `not`, in a `case` with no subject and past an `if` that leaves.
// Two tests of a subtype joined by `and` make the binding both. The
// program runs as written, with no `option_from`.
func TestNarrowing_AnIsTestRuns(t *testing.T) {
	const src = `import std::io

subtype Even Int
    when fn n -> Int.remainder(n, 2) == 0
end

subtype Port Int
    when fn port -> port >= 1 and port <= 65535
end

fn half(n: Even) -> Int
    n / 2
end

fn open(port: Even and Port) -> String
    "open ${port}"
end

fn halve(n: Int) -> Int
    if n is Even(_) then half(n) else n
end

fn serve(n: Int) -> String
    if n is Even(_) and n is Port(_) then open(n) else "closed"
end

fn big?(n: Int) -> Bool
    n is Even(_) and half(n) > 2
end

fn first(xs: List<Int>) -> Int
    if xs is [] then 0 else NonEmptyList.first(xs)
end

fn last(xs: List<Int>) -> Int
    if not xs is [_, ..] then return 0
    NonEmptyList.last(xs)
end

fn share(total: Int, n: Int) -> Int
    if n is (0 or 1) then return total
    total / n
end

fn kind(n: Int) -> String
    case
        n is 0       -> "zero"
        n is Even(_) -> "half ${half(n)}, ${100 / n}"
        _            -> "odd ${100 / n}"
    end
end

fn main()
    io.print("${halve(10)} ${halve(7)}")
    io.print("${serve(8080)} ${serve(7)} ${serve(0)}")
    io.print("${big?(12)} ${big?(4)} ${big?(13)}")
    io.print("${first([4, 5])} ${first([])} ${last([4, 5])} ${last([])}")
    io.print("${share(12, 4)} ${share(12, 0)}")
    io.print("${kind(0)} ${kind(4)} ${kind(5)}")
end
`
	const want = "5 7\nopen 8080 closed closed\nTrue False False\n4 0 5 0\n3 12\nzero half 2, 25 odd 20\n"
	if got := runSourceOutput(t, src); got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}

// Spec §4 *Narrowing*: a binding of a user's subtype of a List or a String
// that a check proves holds something keeps its type and passes where the
// std non-empty subtype is expected, alone and as a member of an
// intersection. The program runs as written.
func TestNarrowing_AUsersCollectionSubtypeRuns(t *testing.T) {
	const src = `import std::io

subtype Short List<Int>
    when fn xs -> Iter.count(xs) < 4
end

subtype Lower String
    when fn s -> String.lowercase(s) == s
end

fn total(xs: Short) -> Int
    Iter.sum(xs)
end

fn first_of(xs: NonEmptyList<Int> and Short) -> Int
    NonEmptyList.first(xs)
end

fn head(s: Short) -> Int
    if s == [] then return 0
    NonEmptyList.first(s) + first_of(s) + total(s)
end

fn last(s: Short) -> Int
    case s
        []      -> -1
        [_, ..] -> NonEmptyList.last(s)
    end
end

fn initial(low: Lower) -> String
    if low is "" then return "?"
    String.take(NonEmptyString.first(low), 1)
end

fn main()
    io.print("${head([4, 5])} ${head([])} ${last([7, 8])} ${last([])}")
    io.print("${initial("abc")} ${initial("")}")
end
`
	const want = "17 0 8 -1\na ?\n"
	if got := runSourceOutput(t, src); got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}
