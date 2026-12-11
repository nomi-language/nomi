package irbuild

import "testing"

// A deferred call's operands are evaluated where the `defer` stands, whatever
// computes them: another call, an `if` or a `case`, an embedded struct
// widened to its enum, a default, a `?` that leaves before the call is
// registered, and a named argument in a lambda's defer. A later rebinding of
// the local does not reach the deferred call.
func TestDeferOperands_AreEvaluatedAtTheDefer(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	verifyLambdaProgram(t, `import std::io

struct Spot
    n: Int
end

enum Shape
    embeds Spot
    Dot
end

fn show(s: Shape) -> Unit
    io.inspect(s)
end

fn label(n: Int) -> String
    io.print("label ${n}")
    "n=${n}"
end

fn get(n: Int) -> Result<Int, String>
    if n > 0 then Ok(n) else Err("neg ${n}")
end

fn note(s: String, suffix: String = "!") -> Unit
    io.print(s + suffix)
end

fn run(n: Int) -> Result<Int, String>
    defer note("first")
    defer note(Int.to_string(try get(n)))
    Ok(n * 10)
end

fn main()
    x = 1
    defer io.print(Debug.inspect(x))
    defer io.print(if x > 0 then "pos" else "neg")
    defer io.print(case x
        1 -> "one"
        _ -> "other"
    end)
    sp = Spot{n: 3}
    defer show(sp)
    defer show(Spot{n: 4})
    defer io.print(label(x + 1))
    x = 5
    io.print("body ${x}")
    io.inspect(run(2))
    io.inspect(run(-1))
    f = fn n: Int ->
        defer note(Int.to_string(n + 1), suffix: "?")
        n
    end
    io.inspect(f(4))
end
`, "label 2\nbody 5\nmust 2\nmust first\nOk(20)\nmust first\nErr(\"neg -1\")\ntry 5\n4\nn=2\nSpot{n: 4}\nSpot{n: 3}\none\npos\n1\n")
}
