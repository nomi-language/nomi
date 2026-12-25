package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// uselessWithPrelude declares the application the fixtures replace fields
// of. It is 11 lines, so a fixture's first line is line 12.
const uselessWithPrelude = `struct App
    port: Int
    name: String
end
fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{port: 3, name: "app"})
end
fn main() end
fn port() -> Int
    App.port
end
`

// A `with` that no statement follows in its block is one error, at the
// `with`, whatever the block is the body of.
func TestUselessWith_Rejected(t *testing.T) {
	cases := []struct {
		name, src string
		line, col int
	}{
		{"function body", `fn quiet()
    with App.port = 4
end`, 13, 5},
		{"if branch, with code after the if", `fn quiet() -> Int
    if True then
        with App.port = 4
    end
    port()
end`, 14, 9},
		{"else branch", `fn quiet(on?: Bool) -> Int
    if on? then
        _ = port()
    else
        with App.port = 4
    end
    port()
end`, 16, 9},
		{"case arm", `fn quiet(n: Option<Int>)
    case n
        Some(p) ->
            with App.port = p

        None ->
            _ = port()
    end
end`, 15, 13},
		{"lambda body", `fn quiet() -> () -> Unit
    fn ->
        with App.port = 4
    end
end`, 14, 9},
		{"begin block", `fn quiet() -> Int
    begin
        with App.port = 4
    end
    port()
end`, 14, 9},
		{"concurrent block", `fn quiet()
    concurrent scope
        _ = Task.spawn(scope, fn -> Unit)
        with App.port = 4
    end
end`, 15, 9},
		{"a lambda in a defer's call", `fn run(f: () -> Unit)
    f()
end
fn quiet() -> Int
    defer run(fn ->
        with App.port = 4
    end)
    port()
end`, 17, 9},
		{"test body", `group "g"
    boot boot(Startup.new())
    test "t"
        assert port() == 3
        with App.port = 4
    end
end`, 16, 9},
		{"a branch that ends a setup", `group "g"
    boot boot(Startup.new())
    setup begin
        if True then
            with App.port = 4
        end
    end
    test "t"
        assert port() == 3
    end
end`, 16, 13},
		{"only a comment after it", `fn quiet()
    with App.port = 4
    // port()
end`, 13, 5},
		{"several in a row", `fn quiet()
    with App.port = 4
    with App.name = "n${App.port}"
end`, 14, 5},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			src := uselessWithPrelude + tc.src + "\n"
			if strings.Contains(tc.src, "Task.") {
				// On the first line, so the lines count as they do without it.
				src = strings.Replace(src, "struct App\n    port: Int\n", "import std::tasks.Task\nstruct App\n    port: Int\n", 1)
				tc.line++
			}
			errs := buildProjectForDefaultConfig(src)
			if len(errs) != 1 {
				t.Fatalf("got %d errors, want 1: %v", len(errs), errs)
			}
			e := errs[0]
			const msg = "this `with` has nothing after it in its block to apply to"
			if e.Code != analysis.UselessWithCode || e.Message != msg || e.Line != tc.line || e.Col != tc.col {
				t.Errorf("got %d:%d %s %q, want %d:%d %s %q", e.Line, e.Col, e.Code, e.Message,
					tc.line, tc.col, analysis.UselessWithCode, msg)
			}
			const help = "a `with` replaces the field until the end of its block: put the code that needs it after the `with`, in the same block"
			if len(e.Hints) != 1 || e.Hints[0] != help {
				t.Errorf("got hints %q, want %q", e.Hints, help)
			}
		})
	}
}

// A `with` a statement follows is accepted, directly or after another
// `with`. So is one that ends a group's `setup`, whose replacements hold
// for the body of the test it serves.
func TestUselessWith_Accepted(t *testing.T) {
	for name, src := range map[string]string{
		"one statement after it": `fn quiet() -> Int
    with App.port = 4
    port()
end`,
		"another with and then a statement": `fn quiet() -> Int
    with App.port = 4
    with App.name = "n${App.port}"
    port()
end`,
		"the end of a setup": `group "g"
    boot boot(Startup.new())
    setup begin
        with App.port = 4
    end
    test "t"
        assert port() == 4
    end
end`,
		"the end of a setup in subtests": `group "g"
    subtests [("four", 4), ("five", 5)], (_name, n)
        boot boot(Startup.new())
        setup begin
            with App.port = n
        end
        test "t"
            assert port() == n
        end
    end
end`,
	} {
		t.Run(name, func(t *testing.T) {
			expectNoErrorsT(t, buildProjectForDefaultConfig(uselessWithPrelude+src+"\n"))
		})
	}
}

// A `with` that can never run is the unreachable-code error alone.
func TestUselessWith_AfterAnExitIsUnreachable(t *testing.T) {
	errs := buildProjectForDefaultConfig(uselessWithPrelude + `fn quiet()
    return
    with App.port = 4
end
`)
	if len(errs) != 1 || errs[0].Code != analysis.UnreachableCodeCode {
		t.Fatalf("got %v, want the unreachable-code error alone", errs)
	}
}
