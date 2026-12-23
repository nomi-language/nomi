package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// bootSignatureMsg is the checker's rejection of an entry boot that takes
// any other parameters than a Startup and the program's TaskScope, in that
// order.
const bootSignatureMsg = "boot takes no parameter, `startup: Startup`, `scope: TaskScope`, or both in that order, and returns the application struct in a Result: `fn boot(startup: Startup, scope: TaskScope) -> Result<App, E>`"

func TestScopedValuesRejectInvalidBootSignatures(t *testing.T) {
	for signature, want := range map[string]string{
		"(startup: Startup, other: Startup) -> MyApp":           bootSignatureMsg,
		"(port: Int) -> MyApp":                                  bootSignatureMsg,
		"(clock: Int) -> MyApp":                                 bootSignatureMsg,
		"(startup: Startup, clock: Int) -> MyApp":               bootSignatureMsg,
		"(scope: TaskScope, startup: Startup) -> MyApp":         bootSignatureMsg,
		"(scope: TaskScope, other: TaskScope) -> MyApp":         bootSignatureMsg,
		"(startup: Startup, scope: TaskScope, n: Int) -> MyApp": bootSignatureMsg,
		"<T>() -> MyApp":                                        bootSignatureMsg,
		"(startup: Startup) -> (Int, MyApp)":                    "boot must return `Result<App, E>`",
	} {
		expectErrorT(t, buildProjectForDefaultConfig("import std::tasks.TaskScope\nstruct MyApp\n    port: Int\nend\nfn boot"+signature+"\n    MyApp{port: 3}\nend\nfn main()\nend"), want)
	}
}

// A boot takes no parameter, a Startup, the program's scope, or both, the
// Startup first.
func TestBootTakesAStartupAndTheProgramsScope(t *testing.T) {
	for _, params := range []string{"", "_startup: Startup", "_scope: TaskScope", "_startup: Startup, _scope: TaskScope", "_startup: Startup = Startup{}, _scope: TaskScope"} {
		expectNoErrorsT(t, buildProjectForDefaultConfig("import std::tasks.{TaskScope}\nstruct MyApp\n    port: Int\n    scope: Option<TaskScope>\nend\nfn boot("+params+") -> Result<MyApp, String>\n    Ok(MyApp{port: 3, scope: None})\nend\nfn main()\nend"))
	}
}

// A group's `boot` line leaves the program's scope out, whatever else the
// boot takes, and writing one is an error. A test that calls boot as a
// function gives it a scope as any call does.
func TestBootLineLeavesTheScopeOut(t *testing.T) {
	src := func(params, line string) string {
		return `import std::tasks.TaskScope
struct MyApp
    background: TaskScope
end
fn boot(` + params + `) -> Result<MyApp, String>
    Ok(MyApp{background: scope})
end
fn main()
end
fn any() -> TaskScope
    MyApp.background
end
` + line
	}
	group := func(call string) string {
		return "group \"g\"\n  boot " + call + "\n  test \"t\"\n    assert 1 == 1\n  end\nend\n"
	}
	const scope, both, defaulted = "scope: TaskScope", "_startup: Startup, scope: TaskScope", "_startup: Startup = Startup{}, scope: TaskScope"
	for _, src := range []string{
		src(scope, group("boot()")),
		src(both, group("boot(Startup{})")),
		src(defaulted, group("boot()")),
		src(defaulted, group("boot(Startup{})")),
		src(scope, "test \"t\"\n  concurrent s\n    assert boot(s) is Ok(_)\n    Ok(Unit)\n  end\nend\n"),
	} {
		expectNoErrorsT(t, buildProjectForDefaultConfig(src))
	}
	expectErrorT(t, buildProjectForDefaultConfig(src(both, group("boot()"))), "missing '_startup'")
	expectErrorT(t, buildProjectForDefaultConfig(src(scope, "test \"t\"\n  assert boot() is Ok(_)\nend\n")), "missing 'scope'")
	expectErrorT(t, buildProjectForDefaultConfig(src(scope, group("boot(any())"))), "a group's `boot` line leaves out the scope")
}

// A boot that returns the application struct bare is one error, at its
// result annotation, whose help names the Result to declare and the `Ok` to
// wrap; the program's field reads still resolve against the struct, so
// nothing else is reported.
func TestBootReturningTheStructBareIsAnErrorAtItsAnnotation(t *testing.T) {
	errs := buildProjectForDefaultConfig("struct MyApp\n    port: Int\nend\nfn boot() -> MyApp\n    MyApp{port: 3}\nend\nfn main()\n    _ = MyApp.port\nend")
	if len(errs) != 1 {
		t.Fatalf("want one error, got %d: %v", len(errs), errs)
	}
	e := errs[0]
	if e.Message != analysis.BootResultMsg || e.Line != 4 || e.Col != 14 {
		t.Fatalf("got %v at %d:%d, want %q at 4:14", e.Message, e.Line, e.Col, analysis.BootResultMsg)
	}
	if len(e.Hints) != 1 || !strings.Contains(e.Hints[0], "`-> Result<MyApp, String>`") || !strings.Contains(e.Hints[0], "`Ok(...)`") {
		t.Fatalf("help %q does not name the Result and the Ok", e.Hints)
	}
}

// A boot's application type is its Result's Ok type: field reads resolve
// against it, and `?` in its body propagates to the boot's own Result as
// in any function's.
func TestBootResultsOkTypeIsTheApplicationType(t *testing.T) {
	expectNoErrorsT(t, buildProjectForDefaultConfig(`
struct MyApp
    port: Int
end
fn port(text: String) -> Result<Int, String>
    if text == "" then Err("no port") else Ok(3)
end
fn boot(startup: Startup) -> Result<MyApp, String>
  p = try port(List.first(startup.args) |> Option.with_default(""))
  Ok(MyApp{port: p})
end
fn main()
    _ = MyApp.port
end`))
	// The try's error must fit the boot's.
	expectErrorT(t, buildProjectForDefaultConfig(`
struct MyApp
    port: Int
end
fn port() -> Result<Int, Int>
    Ok(3)
end
fn boot() -> Result<MyApp, String>
  p = try port()
  Ok(MyApp{port: p})
end
fn main()
    _ = MyApp.port
end`), "`try` error type mismatch: expected String, got Int")
}

// An entry boot takes no parameter, or a Startup, which may have a default.
// TestBootTakesAStartupAndTheProgramsScope holds the forms with a scope.
func TestScopedValuesAcceptBootSignatures(t *testing.T) {
	for _, boot := range []string{
		"fn boot() -> Result<MyApp, String>\n    Ok(MyApp{port: 3})\nend",
		"fn boot(startup: Startup) -> Result<MyApp, String>\n    Ok(MyApp{port: Iter.count(startup.args)})\nend",
		"fn boot(startup: Startup = Startup{}) -> Result<MyApp, String>\n    Ok(MyApp{port: Iter.count(startup.args)})\nend",
		"fn boot(startup: Startup = Startup{args: [\"-v\"]}) -> Result<MyApp, String>\n    Ok(MyApp{port: Iter.count(startup.args)})\nend",
	} {
		expectNoErrorsT(t, buildProjectForDefaultConfig("struct MyApp\n    port: Int\nend\n"+boot+"\nfn main() end"))
	}
}

// A group's `boot` line is an ordinary call against the boot's signature: no
// argument for a boot with no parameter or a defaulted one, one Startup for a
// boot that takes one.
func TestScopedValuesBootLineChecksTheBootsSignature(t *testing.T) {
	const group = "\ngroup \"g\"\n  boot boot(%s)\n  test \"reads\"\n    assert MyApp.port >= 0\n  end\nend"
	for _, tc := range []struct{ boot, arg, want string }{
		{"fn boot() -> Result<MyApp, String>\n    Ok(MyApp{port: 3})\nend", "", ""},
		{"fn boot(startup: Startup = Startup{}) -> Result<MyApp, String>\n    Ok(MyApp{port: Iter.count(startup.args)})\nend", "", ""},
		{"fn boot(startup: Startup = Startup{}) -> Result<MyApp, String>\n    Ok(MyApp{port: Iter.count(startup.args)})\nend", "Startup{args: [\"a\"]}", ""},
		{"fn boot(startup: Startup) -> Result<MyApp, String>\n    Ok(MyApp{port: Iter.count(startup.args)})\nend", "Startup{}", ""},
		{"fn boot(startup: Startup) -> Result<MyApp, String>\n    Ok(MyApp{port: Iter.count(startup.args)})\nend", "", "expected 1 argument, got 0"},
		{"fn boot() -> Result<MyApp, String>\n    Ok(MyApp{port: 3})\nend", "Startup{}", "expected 0 arguments, got 1"},
		{"fn boot(startup: Startup) -> Result<MyApp, String>\n    Ok(MyApp{port: Iter.count(startup.args)})\nend", "3", "argument 1: expected Startup, got Int"},
	} {
		src := "\nstruct MyApp\n    port: Int\nend\n" + tc.boot + "\nfn main() end" + fmt.Sprintf(group, tc.arg)
		errs := buildProjectForDefaultConfig(src)
		if tc.want == "" {
			expectNoErrorsT(t, errs)
		} else {
			expectErrorT(t, errs, tc.want)
		}
	}
}

// Startup's fields default to empty.
func TestScopedValuesStartupFieldsDefaultToEmpty(t *testing.T) {
	expectNoErrorsT(t, buildProjectForDefaultConfig(`
fn main()
  empty = Startup{}
  _ = Iter.count(empty.args) + Map.size(empty.env)
  verbose = Startup{args: ["-v"]}
  _ = verbose.env
end`))
}
