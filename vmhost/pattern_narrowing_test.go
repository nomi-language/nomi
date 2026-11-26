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
// subtype is expected, with no `try_from`.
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
