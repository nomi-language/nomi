package irbuild

import "testing"

// A `?` whose boundary's error type is an interface takes a concrete
// implementor's error (spec §11): the Err edge holds the error as the
// interface, a type std names its impl by and one the program declares
// alike.
func TestTry_IntoAnInterfaceErrorBoundary(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
struct Code { n: Int }
impl Display for Code {
  fn to_string(c: Code) -> String { "code ${c.n}" }
}
fn parse(ok: Bool) -> Result<Int, String> { if ok { Ok(42) } else { Err("bad") } }
fn check(ok: Bool) -> Result<Int, Code> { if ok { Ok(1) } else { Err(Code{n: 7}) } }
fn both(a: Bool, b: Bool) -> Result<Int, Display> {
  x = parse(a)?
  y = check(b)?
  Ok(x + y)
}
fn show(r: Result<Int, Display>) -> String {
  case r { Ok(n) -> "ok ${n}" Err(e) -> "err ${e}" }
}
fn main() {
  io.print(show(both(True, True)))
  io.print(show(both(False, True)))
  io.print(show(both(True, False)))
}
`, "ok 43\nerr bad\nerr code 7\n")
}

// A program's own interface as the boundary's error type, taking a struct
// and an enum with an `embeds` variant, whose values enter it boxed.
func TestTry_IntoAProgramInterfaceErrorBoundary(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
interface Problem {
  fn describe(p: self) -> String
}
struct Missing { key: String }
enum Failure {
  embeds Missing
  Timeout
}
impl Problem for Missing {
  fn describe(m: Missing) -> String { "missing ${m.key}" }
}
impl Problem for Failure {
  fn describe(f: Failure) -> String {
    case f { .Timeout -> "failure: timeout" _ -> "failure: other" }
  }
}
fn lookup(n: Int) -> Result<Int, Missing> { if n > 0 { Ok(n) } else { Err(Missing{key: "n"}) } }
fn wait(n: Int) -> Result<Int, Failure> { if n < 10 { Ok(n * 2) } else { Err(.Timeout) } }
fn run(n: Int) -> Result<Int, Problem> {
  a = lookup(n)?
  b = wait(a)?
  Ok(b)
}
fn show(r: Result<Int, Problem>) -> String {
  case r { Ok(n) -> "ok ${n}" Err(e) -> "err ${Problem.describe(e)}" }
}
fn main() {
  io.print(show(run(3)))
  io.print(show(run(0)))
  io.print(show(run(20)))
}
`, "ok 6\nerr missing n\nerr failure: timeout\n")
}

// A `?` whose boundary's error type is an enum that embeds the operand's
// error type widens the error into the embedding variant, as a binding of
// the enum's type does.
func TestTry_IntoAnEmbeddingErrorBoundary(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
struct Missing { key: String }
enum Failure {
  embeds Missing
  Timeout
}
fn lookup(n: Int) -> Result<Int, Missing> { if n > 0 { Ok(n) } else { Err(Missing{key: "n"}) } }
fn run(n: Int) -> Result<Int, Failure> {
  a = lookup(n)?
  Ok(a)
}
fn main() {
  io.inspect(run(3))
  widened: Failure = Missing{key: "n"}
  io.inspect(run(0) == Err(widened))
  case run(0) {
    Err(.Timeout) -> io.print("timeout")
    Err(.Missing{key:}) -> io.print("missing ${key}")
    Ok(_) -> io.print("ok")
  }
}
`, "Ok(3)\nTrue\nmissing n\n")
}

// A `?` whose error is a structure the boundary's error type holds at wider
// type arguments rebuilds it there: a List of Ints as a List of Displays,
// a Maybe of an embedded struct as a Maybe of the enum.
func TestTry_IntoAWiderStructuredErrorBoundary(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
struct Missing { key: String }
enum Failure {
  embeds Missing
  Timeout
}
fn codes(n: Int) -> Result<Int, List<Int>> { if n > 0 { Ok(n) } else { Err([n, 1]) } }
fn shown(n: Int) -> Result<Int, List<Display>> {
  a = codes(n)?
  Ok(a)
}
fn lookup(n: Int) -> Result<Int, Maybe<Missing>> { if n > 0 { Ok(n) } else { Err(Some(Missing{key: "k"})) } }
fn failed(n: Int) -> Result<Int, Maybe<Failure>> {
  a = lookup(n)?
  Ok(a)
}
fn main() {
  io.print(case shown(0) { Ok(_) -> "ok" Err(es) -> "${es}" })
  io.print(case shown(2) { Ok(n) -> "ok ${n}" Err(es) -> "${es}" })
  io.inspect(failed(0))
  io.inspect(failed(4))
}
`, "[0, 1]\nok 2\nErr(Some(Missing{key: \"k\"}))\nOk(4)\n")
}
