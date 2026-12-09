package analysis_test

import (
	"slices"
	"strings"
	"testing"
)

// A pipe stage is the call with the piped value as its first argument (spec
// §8 *Pipes*), so a value piped into the call form of a subtype or of a type
// with a rule is checked as the prefix call's argument is: a literal is the
// literal the call form takes, recorded for the same rules, and a computed
// value is the same error.

const pipedCallFormDecls = `type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

type Percent Int
    when fn n -> n <= 100
end

type Short<T> List<T>
    when fn xs -> List.length(xs) < 4
end

type Tiny<T> Short<T>
    when fn Short(xs) -> List.length(xs) < 2
end

type UserId PositiveInt end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end

struct Point
    x: Int
    y: Int
end

subtype Right Point
    when fn p -> p.x >= 0
end

enum Held
    embeds Few
    embeds Percent
end

`

func TestPipedCallForm_ALiteralIsCheckedAsThePrefixCallsArgument(t *testing.T) {
	for _, tc := range []struct{ name, prefix, piped string }{
		{"a number into a subtype", "PositiveInt(5)", "5 |> PositiveInt()"},
		{"a number into a validated type", "Percent(50)", "50 |> Percent()"},
		{"a number into a type over a subtype", "UserId(5)", "5 |> UserId()"},
		{"a list into a validated type", "Few([1])", "[1] |> Few()"},
		{"the empty list into a validated type", "Few([])", "[] |> Few()"},
		{"a list into a subtype", "Pair([1, 2])", "[1, 2] |> Pair()"},
		{"a tuple into a subtype", "Asc((1, 2))", "(1, 2) |> Asc()"},
		{"a struct literal into a subtype", "Right(Point{x: 1, y: 2})", "Point{x: 1, y: 2} |> Right()"},
		{"an unnamed struct literal into a subtype", "Right({x: 1, y: 2})", "{x: 1, y: 2} |> Right()"},
		{"a list into a generic type over a type", `Tiny(["a"])`, `["a"] |> Tiny()`},
		{"the inner type's named literal into a type over it", `Tiny(Short["a"])`, `Short["a"] |> Tiny()`},
		{"a list into a generic type at written arguments", "Short<Float>([1.5])", "[1.5] |> Short<Float>()"},
		{"a list through an enum that embeds the type", "Held.Few([1])", "[1] |> Held.Few()"},
		{"a number through an enum that embeds the type", "Held.Percent(50)", "50 |> Held.Percent()"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var records [2][]string
			for i, form := range []string{tc.prefix, tc.piped} {
				fa, errs := checkSubtypeLits(pipedCallFormDecls + "fn main()\n    _a = " + form + "\nend\n")
				if len(errs) != 0 {
					t.Fatalf("the checker rejects `%s`: %v", form, errs)
				}
				records[i] = recordedChecks(fa)
				if len(records[i]) == 0 {
					t.Fatalf("`%s` records no literal to check", form)
				}
			}
			if !slices.Equal(records[0], records[1]) {
				t.Errorf("the prefix form records %q and the piped form %q", records[0], records[1])
			}
		})
	}
}

// What the prefix call refuses, the piped stage refuses with the same
// error, the call form spelled as the stage where the message spells it.
func TestPipedCallForm_AValueThePrefixCallRefusesIsRefused(t *testing.T) {
	for _, tc := range []struct{ name, sig, prefix, piped, want string }{
		{"a computed list into a validated type", "xs: List<Int>", "Few(xs)", "xs |> Few()",
			"Few(...) takes a literal: Few is a validated type, and a List<Int> computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`"},
		{"a list with a computed element", "n: Int", "Few([1, n])", "[1, n] |> Few()",
			"Few(...) takes a literal: Few is a validated type, and a value computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`"},
		{"a computed tuple into a subtype", "t: (Int, Int)", "Asc(t)", "t |> Asc()",
			"Asc(...) takes a literal: Asc is a subtype, and a (Int, Int) computed when the program runs may not satisfy its rule"},
		{"a tuple with a computed element", "n: Int", "Asc((1, n))", "(1, n) |> Asc()",
			"Asc is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not"},
		{"a computed Int into a type over a subtype", "n: Int", "UserId(n)", "n |> UserId()",
			"UserId(...) takes a literal or a PositiveInt: UserId wraps the subtype PositiveInt, and an Int computed when the program runs may not be one"},
		{"a literal of another shape", "", `Few("x")`, `"x" |> Few()`, "type mismatch: expected Few, got String"},
		{"a computed list through an enum that embeds the type", "xs: List<Int>", "Held.Few(xs)", "xs |> Held.Few()",
			"Held.Few(...) takes a literal: Few is a validated type, and a List<Int> computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`"},
		{"a name that is not bound", "", "Few(nope)", "nope |> Few()", "undefined variable 'nope'"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			for _, form := range []string{tc.prefix, tc.piped} {
				fa, errs := checkSubtypeLits(pipedCallFormDecls + "fn f(" + tc.sig + ")\n    _a = " + form + "\nend\n")
				errs = withoutUnusedBindingErrors(errs)
				want := tc.want
				if form == tc.piped {
					// A subtype's message spells the form it refused.
					want = strings.Replace(want, "Asc(...) takes", "Asc() takes", 1)
				}
				if len(errs) == 0 {
					t.Fatalf("the checker admits `%s`; want %q", form, want)
				}
				if len(errs) != 1 || errs[0].Message != want {
					t.Fatalf("`%s`: errors %v, want the one %q", form, errs, want)
				}
				if got := recordedChecks(fa); len(got) != 0 {
					t.Errorf("`%s` records %q, want no literal", form, got)
				}
			}
		})
	}
}

// A value that is already what the call form builds from, or already of a
// subtype, passes piped as it passes the prefix call, with nothing recorded.
func TestPipedCallForm_AValueAlreadyCheckedPasses(t *testing.T) {
	for _, tc := range []struct{ name, sig, prefix, piped string }{
		{"a value of the subtype", "a: Asc", "Asc(a)", "a |> Asc()"},
		{"a value of the subtype a type wraps", "p: PositiveInt", "UserId(p)", "p |> UserId()"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			for _, form := range []string{tc.prefix, tc.piped} {
				fa, errs := checkSubtypeLits(pipedCallFormDecls + "fn f(" + tc.sig + ")\n    _a = " + form + "\nend\n")
				if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
					t.Fatalf("the checker rejects `%s`: %v", form, errs)
				}
				if got := recordedChecks(fa); len(got) != 0 {
					t.Errorf("`%s` records %q, want no literal", form, got)
				}
			}
		})
	}
}

// A stage with arguments of its own, which the call form does not take, is
// its one error, and the piped value is still checked.
func TestPipedCallForm_AStageWithMoreArgumentsStillChecksItsHead(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"more arguments", "_a = [1] |> Few(2)", []string{"Few takes the piped value as its only argument, got 1 more"}},
		{"more arguments and an unbound head", "_a = nope |> Few(2)",
			[]string{"undefined variable 'nope'", "Few takes the piped value as its only argument, got 1 more"}},
		{"through an enum, and an unbound head", "_a = nope |> Held.Few(2)",
			[]string{"undefined variable 'nope'", "Held.Few takes the piped value as its only argument, got 1 more"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(pipedCallFormDecls + "fn main()\n    " + tc.body + "\nend\n")
			var got []string
			for _, e := range withoutUnusedBindingErrors(errs) {
				got = append(got, e.Message)
			}
			if len(got) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if !slices.Equal(got, tc.want) {
				t.Fatalf("errors %q, want %q", got, tc.want)
			}
		})
	}
}

// A validated struct's call form checks its argument too, so a record piped
// into it, by the struct's name or through an enum that embeds it, is the
// prefix call's argument: a literal is recorded for the rule, and what the
// prefix call refuses is the same error piped.
const pipedStructCallFormDecls = `struct Span
    low: Int
    high: Int
    when fn span -> span.low <= span.high
end

struct Plain
    x: Int
end

enum Amount
    embeds Span
    embeds Plain
    Zero
end

`

func TestPipedCallForm_ALiteralPipedIntoAValidatedStructIsRecordedForItsRule(t *testing.T) {
	for _, tc := range []struct{ name, prefix, piped string }{
		{"by the struct's name", "Span({low: 1, high: 3})", "{low: 1, high: 3} |> Span()"},
		{"a literal that breaks the rule", "Span({low: 3, high: 1})", "{low: 3, high: 1} |> Span()"},
		{"through an enum that embeds the struct", "Amount.Span({low: 1, high: 3})", "{low: 1, high: 3} |> Amount.Span()"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var records [2][]string
			for i, form := range []string{tc.prefix, tc.piped} {
				fa, errs := checkSubtypeLits(pipedStructCallFormDecls + "fn main()\n    _a = " + form + "\nend\n")
				if len(errs) != 0 {
					t.Fatalf("the checker rejects `%s`: %v", form, errs)
				}
				records[i] = recordedChecks(fa)
				if len(records[i]) == 0 {
					t.Fatalf("`%s` records no literal to check, so its rule is never run", form)
				}
			}
			if !slices.Equal(records[0], records[1]) {
				t.Errorf("the prefix form records %q and the piped form %q", records[0], records[1])
			}
		})
	}
}

func TestPipedCallForm_AValidatedStructRefusesPipedWhatItsPrefixCallRefuses(t *testing.T) {
	const computed = ": Span is a validated struct, and a record computed when the program runs may not satisfy its rule"
	const widens = "Amount.Span constructs a Span with Amount.Span{...} or Amount.Span({...}); this argument is already a Span — use it where an Amount is expected and it widens"
	for _, tc := range []struct{ name, prefix, piped, want string }{
		{"a computed record", "Span(r)", "r |> Span()", "Span(...) takes a literal" + computed},
		{"a computed record through an enum", "Amount.Span(r)", "r |> Amount.Span()", "Amount.Span(...) takes a literal" + computed},
		{"a literal with a computed field", "Span({low: n, high: 3})", "{low: n, high: 3} |> Span()",
			"Span is a validated struct: a literal of it is checked when the program is compiled, so each field is a literal, and `low` is not"},
		{"a literal with a computed field through an enum", "Amount.Span({low: n, high: 3})", "{low: n, high: 3} |> Amount.Span()",
			"Span is a validated struct: a literal of it is checked when the program is compiled, so each field is a literal, and `low` is not"},
		{"a literal that leaves a field out", "Span({low: 1})", "{low: 1} |> Span()", "missing field 'high' of Span"},
		{"a literal that leaves a field out, through an enum", "Amount.Span({low: 1})", "{low: 1} |> Amount.Span()", "missing field 'high' of Amount.Span"},
		{"a value that is a Span already", "Span(s)", "s |> Span()", "Span(...) is not needed: `s` is already a Span"},
		{"a value that is a Span already, through an enum", "Amount.Span(s)", "s |> Amount.Span()", widens},
		{"a name that is not bound", "Span(nope)", "nope |> Span()", "undefined variable 'nope'"},
		{"a literal that is no record", "Span(5)", "5 |> Span()", "Span expects an anonymous struct literal {...} matching its fields, got Int"},
		{"a computed value that is no record", "Span(n)", "n |> Span()", "Span expects an anonymous struct literal {...} matching its fields, got Int"},
		{"a literal that is no record, through an enum", "Amount.Span(5)", "5 |> Amount.Span()", "Amount.Span expects an anonymous struct literal {...} matching its fields, got Int"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			for _, form := range []string{tc.prefix, tc.piped} {
				fa, errs := checkSubtypeLits(pipedStructCallFormDecls + "fn f(n: Int, s: Span)\n    r = {low: n, high: 3}\n    _a = " + form + "\nend\n")
				errs = withoutUnusedBindingErrors(errs)
				want := tc.want
				if form == tc.piped {
					// The message spells the form it says is not needed.
					want = strings.Replace(want, "Span(...) is not needed", "Span() is not needed", 1)
				}
				if len(errs) == 0 {
					t.Fatalf("the checker admits `%s`; want %q", form, want)
				}
				if len(errs) != 1 || errs[0].Message != want {
					t.Fatalf("`%s`: errors %v, want the one %q", form, errs, want)
				}
				if got := recordedChecks(fa); len(got) != 0 {
					t.Errorf("`%s` records %q, want no literal", form, got)
				}
			}
		})
	}
}

// A validated struct's stage with arguments of its own is its one error, and
// the piped value, which the pipe left to the stage, is still checked.
func TestPipedCallForm_AValidatedStructsStageWithMoreArgumentsStillChecksItsHead(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"more arguments and an unbound head", "_a = nope |> Span(2)",
			[]string{"undefined variable 'nope'", "Span takes the piped record as its only argument, got 1 more"}},
		{"through an enum, and an unbound head", "_a = nope |> Amount.Span(2)",
			[]string{"undefined variable 'nope'", "Amount.Span takes the piped value as its only argument, got 1 more"}},
		{"type arguments the struct does not take, and an unbound head", "_a = nope |> Span<Int>()",
			[]string{"expected 0 type argument(s), got 1", "undefined variable 'nope'"}},
		// An unbound argument is its one error for a struct with no rule
		// too, in both forms.
		{"an unbound argument of a struct with no rule", "_a = Plain(nope)", []string{"undefined variable 'nope'"}},
		{"an unbound head of a struct with no rule", "_a = nope |> Plain()", []string{"undefined variable 'nope'"}},
		{"an unbound argument through an enum", "_a = Amount.Span(nope)", []string{"undefined variable 'nope'"}},
		{"an unbound head through an enum", "_a = nope |> Amount.Span()", []string{"undefined variable 'nope'"}},
		{"an unbound argument of a variant that embeds a struct with no rule", "_a = Amount.Plain(nope)", []string{"undefined variable 'nope'"}},
		{"an unbound head of a variant that embeds a struct with no rule", "_a = nope |> Amount.Plain()", []string{"undefined variable 'nope'"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(pipedStructCallFormDecls + "fn main()\n    " + tc.body + "\nend\n")
			var got []string
			for _, e := range withoutUnusedBindingErrors(errs) {
				got = append(got, e.Message)
			}
			if len(got) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if !slices.Equal(got, tc.want) {
				t.Fatalf("errors %q, want %q", got, tc.want)
			}
		})
	}
}

// A pipe into the call form of a struct with no rule is that call form with
// the piped value as its argument: `x |> Point()` answers as `Point(x)`, a
// literal's fields checked against the struct's, each error where the field
// is written, and a field's lambda typed from the struct.
func TestPipedCallForm_AStructWithNoRuleIsCheckedAsThePrefixCallsArgument(t *testing.T) {
	const decls = `struct Point
    x: Int
    y: Int = 0
end

struct Handler
    run: (Int) -> Int
end

struct Box<T>
    v: T
end

`
	for _, tc := range []struct{ name, prefix, piped, want, at string }{
		{"a field of another type", `Point({x: "s"})`, `{x: "s"} |> Point()`, "field 'x' of Point: expected Int, got String", `"s"`},
		{"a field the struct lacks", `Point({x: 1, z: 1})`, `{x: 1, z: 1} |> Point()`, "Point has no field 'z'", "z"},
		{"a field left out", `Point({y: 1})`, `{y: 1} |> Point()`, "missing field 'x' of Point", "{"},
		{"a value that is no record", "Point(5)", "5 |> Point()", "Point expects an anonymous struct literal {...} matching its fields, got Int", "5"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			for _, form := range []string{tc.prefix, tc.piped} {
				line := "    _a = " + form
				_, errs := checkSubtypeLits(decls + "fn main()\n" + line + "\nend\n")
				if len(errs) == 0 {
					t.Fatalf("the checker admits `%s`; want %q", form, tc.want)
				}
				if len(errs) != 1 || errs[0].Message != tc.want {
					t.Fatalf("`%s`: errors %v, want the one %q", form, errs, tc.want)
				}
				if col := strings.Index(line, tc.at) + 1; errs[0].Col != col {
					t.Errorf("`%s`: the error is at column %d, want %d, at `%s`", form, errs[0].Col, col, tc.at)
				}
			}
		})
	}
	for _, form := range []string{
		"{run: fn n -> n + 1} |> Handler()",
		"Handler({run: fn n -> n + 1})",
		"{x: 1} |> Point()",
		"{v: 1} |> Box<Int>()",
	} {
		if _, errs := checkSubtypeLits(decls + "fn main()\n    _a = " + form + "\nend\n"); len(errs) != 0 {
			t.Errorf("the checker rejects `%s`: %v", form, errs)
		}
	}
	if _, errs := checkSubtypeLits(decls + "fn main()\n    _b: Box<List<Int>> = {v: []} |> Box()\nend\n"); len(errs) != 0 {
		t.Errorf("the checker rejects a piped record typed from the expected instance: %v", errs)
	}
}
