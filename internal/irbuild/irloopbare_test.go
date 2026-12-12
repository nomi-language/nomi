package irbuild

import "testing"

// A loop with no `break` called by its selectively imported bare name, or by
// an alias, is std's `Iter.loop` by the checker's reference at the name, so it
// lowers as the qualified loop does: a statement ending main, an Int
// function's tail, and a binding ending a function.
func TestIRLoopEndless_BareAndAliasedLoop(t *testing.T) {
	verifyEndlessTrap(t, `import
    std::io
    std::iter.Iter.{loop, loop as forever}
end

fn spin() -> Int
    forever(0, fn n ->
        io.print("spin ${n}")
        n + 1
    end)
end

fn bound()
    _x = loop(0, fn n ->
        if n == 2 then return 10
        if n == 11 then io.print(1 / must NonZeroInt.option_from(n - 11))
        io.print("bound ${n}")
        n + 1
    end)
end

fn main()
    bound()
    io.inspect(spin())
end
`, "line 16: `NonZeroInt.option_from(n - 11)` found nothing", "bound 0\nbound 1\nbound 10\n")
	verifyEndlessTrap(t, `import
    std::io
    std::iter.Iter.{loop as forever}
end

fn main()
    io.print("start")
    forever(fn ->
        io.print("again")
        io.print(1 / must NonZeroInt.option_from(1 - 1))
    end)
end
`, "line 10: `NonZeroInt.option_from(1 - 1)` found nothing", "start\nagain\n")
}

// A local function named `loop` is an ordinary call: the statement after it
// runs.
func TestIRLoop_LocalFunctionNamedLoopIsACall(t *testing.T) {
	verifyLambdaProgram(t, `import std::io

fn loop(f: () -> Unit)
    f()
    f()
end

fn main()
    loop(fn ->
        io.print("called")
    end)
    io.print("after")
end
`, "called\ncalled\nafter\n")
}
