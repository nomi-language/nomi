package analysis_test

import (
	"strings"
	"testing"
)

// Spec §11's `?` boundary rule, at a `fn` boundary with a DECLARED result
// type. Three parts, all checked at the `?` and all naming both sides:
//
//  1. the boundary must be a `Result` or an `Option`;
//  2. the flavors must agree;
//  3. when both are `Result`s the ERROR TYPES must be the same type.
//
// (3) is the soundness rule: `?` propagates the operand's `Err` payload
// unchanged, so without it a function's declared error type would stop
// describing what it could return, and the failure would surface far away
// (`Display.to_string: no implementation for type 'json.Json.DecodeError'`)
// naming neither the `?` nor the boundary.

func TestTryBoundary_ErrorTypeMustMatch(t *testing.T) {
	src := `fn r() -> Result<Int, Int>
  Err(7)
end
fn f() -> Result<Int, String>
  v = try r()
  Ok(v)
end`
	errs := analyzeConcurrentRaw(src)
	expectConcurrentError(t, errs, "`try` error type mismatch: expected String, got Int")
	// The diagnostic must land on the `?`, not on the function or the
	// binding — that is the whole point of reporting at the site.
	found := false
	for _, e := range errs {
		if strings.Contains(e.Message, "`try` error type mismatch") {
			found = true
			if e.Line != 5 {
				t.Fatalf("expected the diagnostic on the `try` line (5), got line %d", e.Line)
			}
		}
	}
	if !found {
		t.Fatal("no `try` error type mismatch diagnostic")
	}
}

func TestTryBoundary_MatchingErrorTypeIsClean(t *testing.T) {
	src := `fn r() -> Result<Int, String>
  Err("boom")
end
fn f() -> Result<Int, String>
  v = try r()
  Ok(v)
end`
	expectNoConcurrentError(t, analyzeConcurrentRaw(src), "`try` error type mismatch")
}

// The language's answer to a mismatch is conversion AT THE SITE with
// `Result.map_err` (spec §11), not an implicit widening at the boundary.
func TestTryBoundary_MapErrAtTheSiteIsClean(t *testing.T) {
	src := `fn r() -> Result<Int, Int>
  Err(7)
end
fn f() -> Result<Int, String>
  v = try Result.map_err(r(), fn code: Int -> Int.to_string(code))
  Ok(v)
end`
	expectNoConcurrentError(t, analyzeConcurrentRaw(src), "`try` error type mismatch")
}

func TestTryBoundary_OptionCannotPropagateIntoAResult(t *testing.T) {
	src := `fn find() -> Option<Int>
  None
end
fn f() -> Result<Int, String>
  v = try find()
  Ok(v)
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src),
		"`try` on an Option cannot propagate out of a function returning Result<Int, String>")
}

func TestTryBoundary_ResultCannotPropagateIntoAOption(t *testing.T) {
	src := `fn r() -> Result<Int, String>
  Err("boom")
end
fn f() -> Option<Int>
  v = try r()
  Some(v)
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src),
		"`try` on a Result cannot propagate out of a function returning Option<Int>")
}

func TestTryBoundary_OptionIntoOptionIsClean(t *testing.T) {
	src := `fn find() -> Option<Int>
  None
end
fn f() -> Option<Int>
  v = try find()
  Some(v)
end`
	errs := analyzeConcurrentRaw(src)
	expectNoConcurrentError(t, errs, "cannot propagate")
	expectNoConcurrentError(t, errs, "`try` error type mismatch")
}

func TestTryBoundary_NonResultBoundaryIsRejected(t *testing.T) {
	src := `fn r() -> Result<Int, String>
  Err("boom")
end
fn f() -> Int
  v = try r()
  v
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src),
		"`try` cannot propagate a Result out of a function returning Int")
}

// A function with no declared return type has a Unit result, so there is
// nothing for the propagated value to inhabit. This is the `fn main()` shape.
func TestTryBoundary_UndeclaredReturnTypeIsRejected(t *testing.T) {
	src := `fn r() -> Result<Int, String>
  Err("boom")
end
fn f()
  _ = try r()
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src),
		"`try` cannot propagate a Result out of a function returning Unit")
}

// A declared return type that does not resolve is an error at the type. The
// function does not return Unit, so its `?` gets no second error saying it
// does.
func TestTryBoundary_UnresolvedReturnTypeIsNotUnit(t *testing.T) {
	src := `fn r() -> Result<Int, String>
  Err("boom")
end
fn f() -> Result<Int, Missing>
  v = try r()
  Ok(v)
end`
	errs := analyzeConcurrentRaw(src)
	expectConcurrentError(t, errs, `unknown type "Missing"`)
	expectNoConcurrentError(t, errs, "cannot propagate")
}

// A test body declares NO result — a propagating `?` there ends the case
// with `test returned early` rather than returning a value anywhere — so the
// boundary rule has nothing to say about it and must stay silent.
func TestTryBoundary_TestBodyIsExempt(t *testing.T) {
	src := `fn r() -> Result<Int, Int>
  Err(7)
end
test "propagates"
  v = try r()
  assert v == 1
end`
	errs := analyzeConcurrentRaw(src)
	expectNoConcurrentError(t, errs, "`try` error type mismatch")
	expectNoConcurrentError(t, errs, "cannot propagate")
}

// An INTERFACE-typed declared error side accepts a concrete implementer, the
// same relaxation an interface-typed parameter gets. This is the one place the
// rule is inhabitation rather than literal equality, and it is deliberate: the
// propagated value's type must inhabit the boundary's declared type.
func TestTryBoundary_InterfaceTypedErrorSideAcceptsAnImplementer(t *testing.T) {
	src := `struct Boom
  why: String
end
impl Display for Boom
  fn to_string(value: Boom) -> String
    value.why
  end
end
fn r() -> Result<Int, Boom>
  Err(Boom{why: "boom"})
end
fn f() -> Result<Int, Display>
  v = try r()
  Ok(v)
end`
	expectNoConcurrentError(t, analyzeConcurrentRaw(src), "`try` error type mismatch")
}

// A generic boundary is not silently satisfied by a concrete error type: the
// function's own type parameter is PROTECTED, so unify does not bind it away.
func TestTryBoundary_GenericBoundaryIsNotSatisfiedByAConcreteError(t *testing.T) {
	src := `fn r() -> Result<Int, String>
  Err("boom")
end
fn f<E>() -> Result<Int, E>
  v = try r()
  Ok(v)
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src), "`try` error type mismatch: expected E, got String")
}

// A generic boundary propagating its OWN error type is clean.
func TestTryBoundary_GenericBoundaryMatchingItsOwnErrorTypeIsClean(t *testing.T) {
	src := `fn f<E>(r: Result<Int, E>) -> Result<Int, E>
  v = try r
  Ok(v)
end`
	expectNoConcurrentError(t, analyzeConcurrentRaw(src), "`try` error type mismatch")
}

// The pipe spelling is the same shape — the parser desugars `x |> f()?`
// into a bare `?` stage over the piped value — so it must be checked too,
// otherwise the rule has a hole the moment anyone writes a pipeline.
func TestTryBoundary_PipeStageIsChecked(t *testing.T) {
	src := `fn f() -> Result<Int, String>
  n =
    try Some(1)
  Ok(n)
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src),
		"`try` on an Option cannot propagate out of a function returning Result<Int, String>")
}

// A `concurrent` block is no boundary: a `try` in it is held to the
// function around the block, whatever the block's own value is.
func TestTryBoundary_ConcurrentBlockIsNoBoundary(t *testing.T) {
	const fail = `fn short_fail() -> Result<Int, String>
  Err("boom")
end
`
	block := func(result, value string) string {
		return fail + "fn demo() -> " + result + `
  n = concurrent scope
    x = Task.spawn(scope, fn -> short_fail())
    try Task.await(x)
  end
  ` + value + `
end`
	}
	expectClean(t, analyzeConcurrent(block("Result<Int, String>", "Ok(n + 1)")))
	expectConcurrentError(t, analyzeConcurrent(block("Unit", "_ = n")),
		"`try` cannot propagate a Result out of a function returning Unit: the enclosing function must return a Result or an Option")
	expectConcurrentError(t, analyzeConcurrent(block("Option<Int>", "Some(n)")),
		"`try` on a Result cannot propagate out of a function returning Option<Int>")
}

// THE INFERRING HALF. A lambda declares no result, so there is nothing to
// launder — its error type IS the `?` site's. What it can still get wrong is
// clause 1: the lambda's result is not a Result or an Option at all, so the
// propagated `Err`/`None` is handed to a caller expecting the success type.
//
// Closing the fn half alone would leave the hole reachable through a lambda.
func TestTryBoundary_LambdaResultCannotHoldAPropagatedResult(t *testing.T) {
	src := `fn parse(n: Int) -> Result<Int, String>
  Ok(n)
end
fn main()
  _ = fn x: Int ->
    v = try parse(x)
    v
  end
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src),
		"`try` cannot propagate a Result out of a lambda whose result is Int")
}

// The `Option` flavor is the reason the accumulator carries a FLAVOR and not
// only an error type: a `?` on an `Option` contributes no error type, so an
// error-type-only accumulator is empty here and cannot see the violation.
func TestTryBoundary_LambdaResultCannotHoldAPropagatedOption(t *testing.T) {
	src := `fn find(n: Int) -> Option<Int>
  Some(n)
end
fn main()
  _ = fn x: Int ->
    v = try find(x)
    v
  end
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src),
		"`try` cannot propagate an Option out of a lambda whose result is Int")
}

func TestTryBoundary_LambdaWithAResultTailIsClean(t *testing.T) {
	src := `fn parse(n: Int) -> Result<Int, String>
  Ok(n)
end
fn main()
  _ = fn x: Int ->
    v = try parse(x)
    Ok(v)
  end
end`
	expectNoConcurrentError(t, analyzeConcurrentRaw(src), "cannot propagate")
}

// A lambda mixing flavors: the `Option` site cannot propagate out of a
// `Result`-tailed lambda.
func TestTryBoundary_LambdaFlavorDisagreement(t *testing.T) {
	src := `fn parse(n: Int) -> Result<Int, String>
  Ok(n)
end
fn find(n: Int) -> Option<Int>
  Some(n)
end
fn main()
  _ = fn x: Int ->
    a = try parse(x)
    b = try find(x)
    Ok(a + b)
  end
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src),
		"`try` on an Option cannot propagate out of a lambda whose result is Result")
}

// A `try` in a block in a lambda is held to the lambda, whose result is what
// the block's value and the `try`s in it make it.
func TestTryBoundary_ConcurrentBlockInALambda(t *testing.T) {
	src := func(value string) string {
		return `fn short_fail() -> Result<Int, String>
  Err("boom")
end
fn demo() -> Unit
  f = fn ->
    concurrent scope
      x = Task.spawn(scope, fn -> short_fail())
      n = try Task.await(x)
      ` + value + `
    end
  end
  _ = f()
end`
	}
	expectClean(t, analyzeConcurrent(src("Ok(n)")))
	expectConcurrentError(t, analyzeConcurrent(src("n")),
		"`try` cannot propagate a Result out of a lambda whose result is Int")
}

// A callback whose body only `break`s still has a result: `break value` is
// `return value` then stop (spec §13), so `break v` with v an Int makes the
// `Iter.loop` callback's result Int, and a `?` there has no Result or
// Option to propagate into (spec §11, clause 1).
func TestTryBoundary_BreakOnlyLambdaBodyHasTheBreakValuesResult(t *testing.T) {
	src := `fn parse(n: Int) -> Result<Int, String>
  Ok(n)
end
fn demo() -> Int
  Iter.loop(0, fn acc ->
    v = try parse(acc)
    break v
  end)
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src),
		"`try` cannot propagate a Result out of a lambda whose result is Int")
}

// The same loop over a Result state holds the `?`: the break value is the
// Result the propagated Err inhabits.
func TestTryBoundary_BreakOnlyLambdaBodyWithAResultHoldsTheTry(t *testing.T) {
	src := `fn parse(n: Int) -> Result<Int, String>
  Ok(n)
end
fn demo() -> Result<Int, String>
  Iter.loop(Ok(0), fn acc: Result<Int, String> ->
    v = try parse(Result.with_default(acc, 0))
    break Ok(v)
  end)
end`
	errs := analyzeConcurrentRaw(src)
	expectNoConcurrentError(t, errs, "cannot propagate")
	expectNoConcurrentError(t, errs, "mismatch")
}

// A callback whose body only `continue`s produces no value, but its result
// is still the one its callee declares: Unit for `Iter.each`, which a `?`
// cannot propagate into (spec §11, clause 1).
func TestTryBoundary_ContinueOnlyLambdaBodyHasTheCallbacksResult(t *testing.T) {
	src := `fn parse(n: Int) -> Result<Int, String>
  Ok(n)
end
fn demo() -> Unit
  Iter.each([1, 2], fn x ->
    _ = try parse(x)
    continue
  end)
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src),
		"`try` cannot propagate a Result out of a lambda whose result is Unit")
}

// The same body in a callback whose declared result is a Result holds the
// `?`.
func TestTryBoundary_ContinueOnlyLambdaBodyWithAResultHoldsTheTry(t *testing.T) {
	src := `fn parse(n: Int) -> Result<Int, String>
  Ok(n)
end
fn demo() -> Result<Int, String>
  Iter.loop(Ok(0), fn acc: Result<Int, String> ->
    _ = try parse(Result.with_default(acc, 0))
    continue
  end)
end`
	expectNoConcurrentError(t, analyzeConcurrentRaw(src), "cannot propagate")
}

// An `assert` in a `concurrent` block returns Err(AssertionFailure) from the
// function around the block, as one in an `if` does, so a function that
// returns no such Result is refused at the assertion.
func TestTryBoundary_AssertionInAConcurrentBlockIsTheFunctions(t *testing.T) {
	src := `fn demo() -> Int
  v = concurrent scope
    assert 1 == 1
    2
  end
  v
end`
	errs := analyzeConcurrentRaw(src)
	expectConcurrentError(t, errs, "`assert` can return AssertionFailure, but the enclosing function returns Int")
	expectNoConcurrentError(t, errs, "cannot propagate")
	expectNoConcurrentError(t, errs, "`try` error type mismatch")
}

// A function returning Result<_, AssertionFailure> holds the assertions in its
// block, whose own value may be anything; one with another error type does not.
func TestTryBoundary_AssertionInABlockOfAnAssertingFunction(t *testing.T) {
	ok := `import std::assertions.{AssertionFailure}

fn demo() -> Result<Int, AssertionFailure>
  n = concurrent scope
    assert 1 == 1
    2
  end
  Ok(n)
end`
	errs := analyzeConcurrentRaw(ok)
	expectNoConcurrentError(t, errs, "assertion")
	expectNoConcurrentError(t, errs, "inconsistent")
	bad := `fn demo() -> Result<Int, String>
  concurrent scope
    assert 1 == 1
    Ok(2)
  end
end`
	expectConcurrentError(t, analyzeConcurrentRaw(bad),
		"`assert` can return AssertionFailure, but the enclosing function returns Result<_, String>")
}
