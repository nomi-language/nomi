package analysis_test

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"strings"
	"testing"
)

// expectClean fails if any diagnostic was produced.
func expectClean(t *testing.T, errs []analysis.TypeError) {
	t.Helper()
	if len(errs) == 0 {
		return
	}
	msgs := make([]string, len(errs))
	for i, e := range errs {
		msgs[i] = e.Error()
	}
	t.Fatalf("expected no diagnostics, got %d:\n  %s", len(errs), strings.Join(msgs, "\n  "))
}

// A lambda whose block's value is `Ok(try Task.await(x))` infers the error
// side of its Result from the `try` in the block (here `String`), so a
// downstream String use of the Err binding type-checks without an annotation.
func TestTryErrInference_LambdaAroundABlockInfersResultErr(t *testing.T) {
	src := `fn short_fail() -> Result<Int, String>
  Err("boom")
end
fn demo() -> String
  f = fn ->
    concurrent scope
      x = Task.spawn(scope, fn -> short_fail())
      Ok(try Task.await(x))
    end
  end
  case f()
    Ok(n) -> "ok"
    Err(e) -> e + "!"
  end
end`
	expectClean(t, analyzeConcurrent(src))
}

// An unannotated lambda whose body is `Ok(parse()?)` infers
// `() -> Result<Int, String>` from the `?` site.
func TestTryErrInference_UnannotatedLambdaInfersResultErr(t *testing.T) {
	src := `fn parse() -> Result<Int, String>
  Ok(1)
end
fn demo() -> String
  f = fn -> Ok(try parse())
  case f()
    Ok(n) -> "ok"
    Err(e) -> e + "!"
  end
end`
	expectClean(t, analyzeConcurrent(src))
}

// Two `?` sites in one boundary with incompatible error types
// (`String` and `Int`) are rejected — the boundary's error type would
// be ambiguous.
func TestTryErrInference_ConflictingTryErrTypes_Rejected(t *testing.T) {
	src := `fn a() -> Result<Int, String>
  Ok(1)
end
fn b() -> Result<Int, Int>
  Ok(2)
end
fn demo() -> Int
  f = fn ->
    concurrent scope
      x = Task.spawn(scope, fn -> a())
      y = Task.spawn(scope, fn -> b())
      r1 = try Task.await(x)
      r2 = try Task.await(y)
      Ok(r1 + r2)
    end
  end
  case f()
    Ok(n) -> n
    Err(_) -> 0
  end
end`
	expectConcurrentError(t, analyzeConcurrent(src), "inconsistent error types in `try` expressions")
}

// An `Option`-flavored boundary is unaffected: `?` on an `Option` carries no
// error type, so nothing is accumulated and the lambda infers `Option<T>`.
func TestTryErrInference_OptionBoundaryUnaffected(t *testing.T) {
	src := `fn find() -> Option<Int>
  Some(1)
end
fn demo() -> Int
  f = fn ->
    concurrent scope
      x = Task.spawn(scope, fn -> find())
      Some(try Task.await(x))
    end
  end
  case f()
    Some(n) -> n
    None -> 0
  end
end`
	expectClean(t, analyzeConcurrent(src))
}

// A normal function with `?` is unchanged — its declared return type
// pins the error side; the accumulator must not disturb it.
func TestTryErrInference_FunctionUnchanged(t *testing.T) {
	src := `fn h() -> Result<Int, String>
  Ok(1)
end
fn g() -> Result<Int, String>
  x = try h()
  Ok(x)
end
fn demo() -> Int
  case g()
    Ok(n) -> n
    Err(_) -> 0
  end
end`
	expectClean(t, analyzeConcurrent(src))
}
