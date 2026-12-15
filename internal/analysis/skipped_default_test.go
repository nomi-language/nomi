package analysis_test

import (
	"strings"
	"testing"
)

const skippedDefaultDecls = `
fn middle(a: Int, b: Int = 10, c: Int) -> Int
  a + b + c
end

fn pick<T>(a: T, b: Int = 10, c: T) -> T
  _ = b
  if a == c then a else c
end

fn with_cb(req: Int, opt: Int = 2, cb: (Int) -> Int) -> Int
  cb(req + opt)
end

fn double(n: Int) -> Int
  n * 2
end
`

// Positional arguments fill parameters in order, so a call cannot leave a
// defaulted parameter empty and fill a required one after it: the spec's
// `middle(1, 2)`. Direct, generic and piped calls each say so.
func TestSkippedDefault_PositionalCannotSkipANonTrailingDefault(t *testing.T) {
	for _, tc := range []struct{ name, call string }{
		{"direct", "middle(1, 2)"},
		{"generic", "pick(1, 2)"},
		{"piped", "1 |> middle(2)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(skippedDefaultDecls + "\nfn demo() -> Int\n  " + tc.call + "\nend\n")
			want := "missing argument for parameter 'c'; positional arguments fill parameters in order " +
				"and cannot skip the defaulted 'b', so pass this one by name (c: ...)"
			for _, e := range errs {
				if e.Message == want {
					return
				}
			}
			t.Fatalf("%s: no %q among %v", tc.call, want, errs)
		})
	}
}

// Named arguments still skip a default, and a trailing callback, lambda or
// function reference, still routes past one, directly and through a pipe.
func TestSkippedDefault_NamedAndTrailingCallbackCallsStayClean(t *testing.T) {
	for _, call := range []string{
		"middle(1, 2, 3)",
		"middle(1, c: 3)",
		"1 |> middle(c: 3)",
		"pick(1, c: 2)",
		"with_cb(1, double)",
		"with_cb(1, fn x -> x)",
		"1 |> with_cb(double)",
	} {
		_, errs := checkSourceWithStdlib(skippedDefaultDecls + "\nfn demo() -> Int\n  " + call + "\nend\n")
		for _, e := range errs {
			if strings.Contains(e.Message, "missing argument") {
				t.Errorf("%s: %s", call, e.Message)
			}
		}
	}
}

// A function passed by a qualified name routes past a default as one passed
// by a bare name does: through a type (`String.length`), an interface or a
// type parameter, directly and through a pipe. `Iter.sort_by`'s defaulted
// `direction` comes before its `key`.
func TestSkippedDefault_AQualifiedFunctionRoutesAsABareOneDoes(t *testing.T) {
	const decls = `
interface Sized
    fn size(value: self) -> Int
end

impl Sized for String
    fn size(s: String) -> Int
        String.length(s)
    end
end

fn sized(s: String, scale: Int = 1, key: (String) -> Int) -> Int
    key(s) * scale
end

fn by_size<T>(xs: List<T>) -> List<T> where T: Sized
    Iter.sort_by(xs, T.size)
end
`
	for _, call := range []string{
		`sized("ab", String.length)`,
		`"ab" |> sized(String.length)`,
		`sized("ab", Sized.size)`,
		`Iter.count(Iter.sort_by(["bb", "a"], String.length))`,
		`Iter.count(by_size(["bb", "a"]))`,
	} {
		_, errs := checkSourceWithStdlib(decls + "\nfn demo() -> Int\n  " + call + "\nend\n")
		if len(errs) > 0 {
			t.Errorf("%s: the front end rejects it: %v", call, errs)
		}
	}
}

// A field of a value is no name: it fills the slot it is written in, even
// where the last parameter takes a function, as it did before a qualified
// name routed.
func TestSkippedDefault_AFieldOfAValueFillsItsOwnSlot(t *testing.T) {
	const src = `
struct Config
    level: Int
end

fn double(n: Int) -> Int
    n * 2
end

fn tuned(a: Int, b: Int = 1, cb: (Int) -> Int = double) -> Int
    cb(a + b)
end

fn demo(config: Config) -> Int
    tuned(1, config.level)
end
`
	if _, errs := checkSourceWithStdlib(src); len(errs) > 0 {
		t.Fatalf("the front end rejects `tuned(1, config.level)`: %v", errs)
	}
}
