package analysis_test

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// bootSignatureMsg is the checker's rejection of an entry boot that takes
// anything but one Startup with no default.
const bootSignatureMsg = "boot takes `startup: Startup` and returns the application struct in a Result: `fn boot(startup: Startup) -> Result<App, E>`"

func TestScopedValuesRejectInvalidBootSignatures(t *testing.T) {
	for signature, want := range map[string]string{
		"() -> MyApp":                                                 bootSignatureMsg,
		"(startup: Startup = make()) -> MyApp":                        bootSignatureMsg,
		"(scope: ConcurrentScope) -> MyApp":                           bootSignatureMsg,
		"(startup: Startup, scope: ConcurrentScope) -> MyApp":         bootSignatureMsg,
		"(startup: Startup, other: Startup) -> MyApp":                 bootSignatureMsg,
		"(port: Int) -> MyApp":                                        bootSignatureMsg,
		"(clock: Int) -> MyApp":                                       bootSignatureMsg,
		"(startup: Startup, clock: Int) -> MyApp":                     bootSignatureMsg,
		"(scope: ConcurrentScope, startup: Startup) -> MyApp":         bootSignatureMsg,
		"(scope: ConcurrentScope, other: ConcurrentScope) -> MyApp":   bootSignatureMsg,
		"(startup: Startup, scope: ConcurrentScope, n: Int) -> MyApp": bootSignatureMsg,
		"<T>() -> MyApp":                                              bootSignatureMsg,
		"(startup: Startup) -> (Int, MyApp)":                          "boot must return `Result<App, E>`",
	} {
		expectErrorT(t, buildProjectForDefaultConfig("struct MyApp\n    port: Int\nend\nfn boot"+signature+"\n    MyApp{port: 3}\nend\nfn main()\nend\nfn make() -> Startup\n    unreachable \"only the signature is read\"\nend"), want)
	}
}

// A program neither writes a Startup nor reads its fields: the type is
// opaque.
func TestStartupIsOpaque(t *testing.T) {
	boot := func(line string) string {
		return "struct MyApp\n    port: Int\nend\nfn boot(startup: Startup) -> Result<MyApp, String>\n    " + line + "\n    Ok(MyApp{port: 3})\nend\nfn main()\nend"
	}
	built := buildProjectForDefaultConfig(boot("dbg Startup{args: []}"))
	expectErrorT(t, built, "constructor of opaque type 'Startup' is private")
	if !hasCode(built, analysis.OpaqueConstructionCode) {
		t.Errorf("building a Startup is refused without the code %s: %v", analysis.OpaqueConstructionCode, built)
	}
	expectErrorT(t, buildProjectForDefaultConfig(boot("dbg startup.args")), "cannot access field 'args' of opaque type 'Startup'")
	expectNoErrorsT(t, buildProjectForDefaultConfig(boot("dbg Startup.args(startup)")))
}

// `Startup.new` is called in test code, the places an entry's boot may be
// called and a group's `boot` line, and nowhere else.
func TestStartupNewIsCalledOnlyInTests(t *testing.T) {
	const prefix = `struct MyApp
    port: Int
end
fn boot(startup: Startup) -> Result<MyApp, String>
    Ok(MyApp{port: Iter.count(Startup.args(startup))})
end
fn main()
end
`
	for name, src := range map[string]string{
		"a test body":           "test \"t\"\n    assert boot(Startup.new()) is Ok(_)\nend\n",
		"a lambda in a test":    "test \"t\"\n    make = fn -> Startup.new()\n    assert boot(make()) is Ok(_)\nend\n",
		"a group's boot line":   "group \"g\"\n    boot boot(Startup.new(args: [\"a\"]))\n    test \"t\"\n        assert MyApp.port == 1\n    end\nend\n",
		"a group's setup":       "group \"g\"\n    setup Startup.new()\n    test \"t\", startup\n        assert boot(startup) is Ok(_)\n    end\nend\n",
		"an attached test":      "//! assert boot(Startup.new()) is Ok(_)\nfn helper() -> Int\n    1\nend\n",
		"a subtests' boot line": "group \"g\"\n    subtests [\"a\"], arg\n        boot boot(Startup.new(args: [arg]))\n        test \"t\"\n            assert MyApp.port == 1\n        end\n    end\nend\n",
	} {
		t.Run(name, func(t *testing.T) { expectNoErrorsT(t, buildProjectForDefaultConfig(prefix+src)) })
	}
	for name, src := range map[string]string{
		"a function":                  "fn make() -> Startup\n    Startup.new()\nend\n",
		"a value in a function":       "fn make() -> Unit\n    f = Startup.new\n    dbg f\nend\n",
		"a value in a test":           "test \"t\"\n    f = Startup.new\n    dbg f\n    assert True\nend\n",
		"a parameter's default":       "fn make(startup: Startup = Startup.new()) -> Startup\n    startup\nend\n",
		"a function a test calls too": "fn make() -> Startup\n    Startup.new()\nend\ntest \"t\"\n    assert boot(make()) is Ok(_)\nend\n",
	} {
		t.Run(name, func(t *testing.T) {
			errs := buildProjectForDefaultConfig(prefix + src)
			if !hasCode(errs, analysis.StartupNewCode) {
				t.Fatalf("want an error coded %s, got %v", analysis.StartupNewCode, errs)
			}
			expectErrorT(t, errs, "`Startup.new` builds a test's startup; a program receives its `Startup` in `boot`")
		})
	}
}

func hasCode(errs []analysis.TypeError, code string) bool {
	return slices.ContainsFunc(errs, func(e analysis.TypeError) bool { return e.Code == code })
}

// A boot that returns the application struct bare is one error, at its
// result annotation, whose help names the Result to declare and the `Ok` to
// wrap; the program's field reads still resolve against the struct, so
// nothing else is reported.
func TestBootReturningTheStructBareIsAnErrorAtItsAnnotation(t *testing.T) {
	errs := buildProjectForDefaultConfig("struct MyApp\n    port: Int\nend\nfn boot(_startup: Startup) -> MyApp\n    MyApp{port: 3}\nend\nfn main()\n    _ = MyApp.port\nend")
	if len(errs) != 1 {
		t.Fatalf("want one error, got %d: %v", len(errs), errs)
	}
	e := errs[0]
	if e.Message != analysis.BootResultMsg || e.Line != 4 || e.Col != 31 {
		t.Fatalf("got %v at %d:%d, want %q at 4:31", e.Message, e.Line, e.Col, analysis.BootResultMsg)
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
  p = try port(List.first(Startup.args(startup)) |> Option.with_default(""))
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
fn boot(_startup: Startup) -> Result<MyApp, String>
  p = try port()
  Ok(MyApp{port: p})
end
fn main()
    _ = MyApp.port
end`), "`try` error type mismatch: expected String, got Int")
}

// An entry boot takes one Startup, read or not.
func TestScopedValuesAcceptBootSignatures(t *testing.T) {
	for _, boot := range []string{unreadBoot, argsBoot} {
		expectNoErrorsT(t, buildProjectForDefaultConfig("struct MyApp\n    port: Int\nend\n"+boot+"\nfn main() end"))
	}
}

const (
	unreadBoot = "fn boot(_startup: Startup) -> Result<MyApp, String>\n    Ok(MyApp{port: 3})\nend"
	argsBoot   = "fn boot(startup: Startup) -> Result<MyApp, String>\n    Ok(MyApp{port: Iter.count(Startup.args(startup))})\nend"
)

// A group's `boot` line is an ordinary call against the boot's signature,
// which takes one Startup.
func TestScopedValuesBootLineChecksTheBootsSignature(t *testing.T) {
	const group = "\ngroup \"g\"\n  boot boot(%s)\n  test \"reads\"\n    assert MyApp.port >= 0\n  end\nend"
	for _, tc := range []struct{ boot, arg, want string }{
		{unreadBoot, "Startup.new()", ""},
		{argsBoot, "Startup.new(args: [\"a\"])", ""},
		{argsBoot, "Startup.new(env: {\"A\" => \"b\"}, args: [\"a\"])", ""},
		{unreadBoot, "", "expected 1 argument, got 0"},
		{argsBoot, "", "expected 1 argument, got 0"},
		{argsBoot, "Startup.new(), Startup.new()", "expected 1 argument, got 2"},
		{argsBoot, "3", "argument 1: expected Startup, got Int"},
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
