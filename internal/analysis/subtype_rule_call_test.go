package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// A call of a subtype's rule narrows (spec §4 *Narrowing*). When a
// subtype's rule is a function's name, a call of that function on a
// parameter or local binding proves, where it is true, that the binding is
// every subtype of its base whose rule is that function and whose parents
// its type already gives it. Each body is ruleCallSource's.

const ruleCallDecls = `fn even?(n: Int) -> Bool
    Int.remainder(n, 2) == 0
end

fn even_too?(n: Int) -> Bool
    even?(n)
end

fn lower?(s: String) -> Bool
    String.lowercase(s) == s
end

fn short?<T>(xs: List<T>) -> Bool
    List.length(xs) < 3
end

subtype Even Int
    when even?
end

subtype Twin Int
    when even?
end

subtype EvenPositive PositiveInt
    when even?
end

subtype Written Int
    when fn n -> even?(n)
end

subtype Lower String
    when lower?
end

subtype Short<T> List<T>
    when short?
end

type Tag String
    when lower?
end

fn half(n: Even) -> Int
    n / 2
end

fn twin(n: Twin) -> Int
    n
end

fn both(n: Even and Twin) -> Int
    n
end

fn even_positive(n: EvenPositive) -> Int
    n
end

fn written(n: Written) -> Int
    n
end

fn lower(s: Lower) -> Int
    String.length(s)
end

fn short(xs: Short<Int>) -> Int
    List.length(xs)
end

fn tag(t: Tag) -> Int
    _ = t
    1
end

`

// ruleCallSource is ruleCallDecls and one function body over the
// parameters n: Int, p: PositiveInt, t: String and xs: List<Int>, returning
// an Int.
func ruleCallSource(body string) string {
	return ruleCallDecls + "fn f(n: Int, p: PositiveInt, t: String, xs: List<Int>) -> Int\n" + body + "\nend\n"
}

// The call narrows the binding wherever a condition narrows, in each form
// that calls the same function.
func TestNarrowing_ACallOfASubtypesRuleNarrowsToIt(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a direct call", "    if even?(n) then half(n) else 0"},
		{"a piped call", "    if n |> even?() then half(n) else 0"},
		{"every subtype with that rule", "    if even?(n) then half(n) + twin(n) + both(n) else 0"},
		{"an early return", "    if not even?(n) then return 0\n    half(n)"},
		{"the right operand of and", "    if even?(n) and half(n) > 2 then 1 else 0"},
		{"a case without a subject", "    case\n        even?(n) -> half(n)\n        _          -> 0\n    end"},
		{"a guard", "    case n\n        _ when even?(n) -> half(n)\n        _                 -> 0\n    end"},
		{"a lambda's parameter", "    [n] |> Iter.map(fn k -> if even?(k) then half(k) else 0) |> Iter.sum()"},
		{"a parent the binding's type gives", "    if even?(p) then even_positive(p) else 0"},
		{"a parent a check gave", "    if n <= 0 then return 0\n    if even?(n) then even_positive(n) else 0"},
		{"a parent the left of and gives", "    if n > 0 and even?(n) then even_positive(n) else 0"},
		{"a parent the left of and gives, piped", "    if n > 0 and (n |> even?()) then even_positive(n) else 0"},
		{"a parent the left of an or that is false gives", "    if n <= 0 or not even?(n) then 0 else even_positive(n)"},
		{"a parent the left of and gives, after a return", "    if not (n > 0 and even?(n)) then return 0\n    even_positive(n)"},
		{"a parent the left of and gives, in a guard", "    case n\n        _ when n > 0 and even?(n) -> even_positive(n)\n        _                          -> 0\n    end"},
		{"a String", "    if lower?(t) then lower(t) else 0"},
		{"a generic subtype", "    if short?(xs) then short(xs) else 0"},
		{"with another fact", "    if even?(n) and n != 0 then half(n) + 100 / n else 0"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, ruleCallSource(tc.body))
		})
	}
}

// Only a direct call of the rule's own function on the binding narrows,
// and only where it is true.
func TestNarrowing_ACallOfASubtypesRuleProvesNoMore(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"where it is false", "    if even?(n) then 0 else half(n)", "expected Even, got Int"},
		{"past a call that is true", "    if even?(n) then return 0\n    half(n)", "expected Even, got Int"},
		{"a function that calls the rule", "    if even_too?(n) then half(n) else 0", "expected Even, got Int"},
		{"the rule through a name", "    rule = even?\n    if rule(n) then half(n) else 0", "expected Even, got Int"},
		{"a lambda rule written out", "    if Int.remainder(n, 2) == 0 then half(n) else 0", "expected Even, got Int"},
		{"a subtype whose rule is a lambda that calls it", "    if even?(n) then written(n) else 0", "expected Written, got Even and Twin"},
		{"an argument that is no binding", "    if even?(n + 0) then half(n) else 0", "expected Even, got Int"},
		{"a parent the binding is not", "    if even?(n) then even_positive(n) else 0", "expected EvenPositive, got Even and Twin"},
		{"a parent another check of the condition does not give", "    if n >= 0 and even?(n) then even_positive(n) else 0", "expected EvenPositive, got Even and NonNegativeInt and Twin"},
		{"a parent checked after the call", "    if even?(n) and n > 0 then even_positive(n) else 0", "expected EvenPositive, got Even and Twin"},
		{"a parent the left of an or checks", "    if n > 0 or even?(n) then even_positive(n) else 0", "expected EvenPositive, got Int"},
		{"a validated type, which is a new type", "    if lower?(t) then tag(t) else 0", "expected Tag, got Lower"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(ruleCallSource(tc.body))
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// nestedIfDecls are the subtypes the tests that compare a form with an `if`
// inside an `if` add to ruleCallDecls.
const nestedIfDecls = `subtype SmallEvenPositive EvenPositive
    when small?
end

subtype LowerSome NonEmptyString
    when lower?
end

subtype Near Int
    when near?
end

fn small?(n: Int) -> Bool
    n < 100
end

fn near?(n: Int) -> Bool
    n < 1000
end

`

// expectNarrowsAsNested fails unless form and nested, two bodies that pass a
// binding to tag, which takes no Int or String, are each refused for the
// type got: the binding has the same type in both.
func expectNarrowsAsNested(t *testing.T, form, nested, got string) {
	t.Helper()
	want := "expected Tag, got " + got
	for _, body := range []string{nested, form} {
		_, errs := checkSourceWithStdlib(nestedIfDecls + ruleCallSource(body))
		expectOnlyError(t, errs, want)
		if msg := withoutUnusedBindingErrors(errs)[0].Message; !strings.HasSuffix(msg, want) {
			t.Fatalf("%s\nwant the error to end %q, got %q", body, want, msg)
		}
	}
}

// The right operand of an `and` that is true, and of an `or` that is false,
// is read where the left one is, so the two prove of a binding what an `if`
// inside an `if` does.
func TestNarrowing_AndProvesWhatNestedIfsDo(t *testing.T) {
	for _, tc := range []struct{ name, and, nested, got string }{
		{"a range, then a rule",
			"    if n > 0 and even?(n) then tag(n) else 0",
			"    if n > 0 then if even?(n) then tag(n) else 0 else 0",
			"Even and EvenPositive and Twin"},
		{"a range, then a rule piped",
			"    if n > 0 and (n |> even?()) then tag(n) else 0",
			"    if n > 0 then if n |> even?() then tag(n) else 0 else 0",
			"Even and EvenPositive and Twin"},
		{"a rule, then the range its subtype needs",
			"    if even?(n) and n > 0 then tag(n) else 0",
			"    if even?(n) then if n > 0 then tag(n) else 0 else 0",
			"Even and Twin"},
		{"a rule that needs what a rule proved",
			"    if n > 0 and even?(n) and small?(n) then tag(n) else 0",
			"    if n > 0 then if even?(n) then if small?(n) then tag(n) else 0 else 0 else 0",
			"Even and SmallEvenPositive and Twin"},
		{"the same, grouped to the right",
			"    if n > 0 and (even?(n) and small?(n)) then tag(n) else 0",
			"    if n > 0 then if even?(n) then if small?(n) then tag(n) else 0 else 0 else 0",
			"Even and SmallEvenPositive and Twin"},
		{"a range, past a rule that does not need it",
			"    if n > 0 and near?(n) and even?(n) then tag(n) else 0",
			"    if n > 0 then if near?(n) then if even?(n) then tag(n) else 0 else 0 else 0",
			"Even and EvenPositive and Near and Twin"},
		{"a String that holds something, then a rule",
			"    if t != \"\" and lower?(t) then tag(t) else 0",
			"    if t != \"\" then if lower?(t) then tag(t) else 0 else 0",
			"Lower and LowerSome"},
		{"a pattern, then a rule",
			"    if n is PositiveInt(_) and even?(n) then tag(n) else 0",
			"    if n is PositiveInt(_) then if even?(n) then tag(n) else 0 else 0",
			"Even and EvenPositive and Twin"},
		{"a range, then a pattern",
			"    if n > 0 and n is Even(_) then tag(n) else 0",
			"    if n > 0 then if n is Even(_) then tag(n) else 0 else 0",
			"Even and PositiveInt"},
		{"two ranges",
			"    if n >= 0 and n != 0 then tag(n) else 0",
			"    if n >= 0 then if n != 0 then tag(n) else 0 else 0",
			"PositiveInt"},
		{"a constant, then a comparison with it",
			"    if p == 3 and n >= p then tag(n) else 0",
			"    if p == 3 then if n >= p then tag(n) else 0 else 0",
			"PositiveInt"},
		{"an or that is false",
			"    if n <= 0 or not even?(n) then 0 else tag(n)",
			"    if n <= 0 then 0 else if not even?(n) then 0 else tag(n)",
			"Even and EvenPositive and Twin"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectNarrowsAsNested(t, tc.and, tc.nested, tc.got)
		})
	}
}

// An arm of a `case` is read where the arms before it did not match, and a
// test of an `else if` chain where the tests before it did not pass, so they
// prove of a binding what an `if` inside an `if` does.
func TestNarrowing_ArmsAndChainsProveWhatNestedIfsDo(t *testing.T) {
	const nested = "    if n > 0 then if even?(n) then tag(n) else 0 else 0"
	const both = "Even and EvenPositive and Twin"
	for _, tc := range []struct{ name, form, nested, got string }{
		{"an arm's condition",
			"    case\n        n <= 0   -> 0\n        even?(n) -> tag(n)\n        _        -> 0\n    end",
			nested, both},
		{"an earlier arm that is the rule's negation",
			"    case\n        n <= 0       -> 0\n        not even?(n) -> 0\n        _            -> tag(n)\n    end",
			nested, both},
		{"three arms",
			"    case\n        n <= 0        -> 0\n        not even?(n)  -> 0\n        not small?(n) -> 0\n        _             -> tag(n)\n    end",
			"    if n > 0 then if even?(n) then if small?(n) then tag(n) else 0 else 0 else 0",
			"Even and SmallEvenPositive and Twin"},
		{"an earlier arm with a guard proves nothing",
			"    case\n        n <= 0 when xs == [] -> 0\n        even?(n)             -> tag(n)\n        _                    -> 0\n    end",
			"    if even?(n) then tag(n) else 0",
			"Even and Twin"},
		{"a pattern after a literal's arm",
			"    case n\n        0       -> 0\n        Even(_) -> tag(n)\n        _       -> 0\n    end",
			"    if n != 0 then if n is Even(_) then tag(n) else 0 else 0",
			"Even and NonZeroInt"},
		{"the name of a pattern after a literal's arm",
			"    case n\n        0            -> 0\n        Even(_) as m -> tag(m)\n        _            -> 0\n    end",
			"    if n != 0 then if n is Even(_) then tag(n) else 0 else 0",
			"Even and NonZeroInt"},
		{"a chain whose branches return",
			"    if n <= 0 then\n        return 0\n    else if not even?(n) then\n        return 0\n    end\n    tag(n)",
			nested, both},
		{"a chain of three",
			"    if n <= 0 then\n        return 0\n    else if not even?(n) then\n        return 0\n    else if not small?(n) then\n        return 0\n    end\n    tag(n)",
			"    if n > 0 then if even?(n) then if small?(n) then tag(n) else 0 else 0 else 0",
			"Even and SmallEvenPositive and Twin"},
		{"a chain whose branches break and continue",
			"    Iter.loop(n, fn k ->\n        if k <= 0 then\n            break 0\n        else if not even?(k) then\n            continue\n        end\n        tag(k)\n    end)",
			"    Iter.loop(n, fn k ->\n        if k > 0 then if even?(k) then tag(k) else 0 else 0\n    end)",
			both},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectNarrowsAsNested(t, tc.form, tc.nested, tc.got)
		})
	}
}

// A rule whose parameter is the parent itself is called only of a binding
// that is one, which a check the call is made after may prove: the left of
// an `and`, an earlier arm of a `case` or an earlier test of an `else if`
// chain. Where none does, the call is the error it is anywhere, and it
// proves nothing.
func TestNarrowing_ACallOfARuleOverTheParent(t *testing.T) {
	source := func(body string) string {
		return `subtype Port PositiveInt
    when in_range?
end

fn in_range?(n: PositiveInt) -> Bool
    n <= 65535
end

fn port(p: Port) -> Int
    p
end

fn f(n: Int) -> Int
` + body + `
end
`
	}
	and := func(cond string) string { return "    if " + cond + " then port(n) else 0" }
	arms := func(first string) string {
		return "    case\n        " + first + " -> 0\n        in_range?(n) -> port(n)\n        _ -> 0\n    end"
	}
	negated := func(first string) string {
		return "    case\n        " + first + " -> 0\n        not in_range?(n) -> 0\n        _ -> port(n)\n    end"
	}
	chain := func(first string) string {
		return "    if " + first + " then\n        return 0\n    else if not in_range?(n) then\n        return 0\n    end\n    port(n)"
	}
	for _, tc := range []struct{ name, body string }{
		{"the left of an and proves the parent", and("n > 0 and in_range?(n)")},
		{"an earlier arm proves the parent", arms("n <= 0")},
		{"an earlier arm proves the parent, before the rule's negation", negated("n <= 0")},
		{"an earlier test of a chain proves the parent", chain("n <= 0")},
	} {
		t.Run(tc.name, func(t *testing.T) { expectChecks(t, source(tc.body)) })
	}
	less := []string{"expected PositiveInt, got NonNegativeInt", "expected Port, got NonNegativeInt"}
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"the left of an and proves less than the parent", and("n >= 0 and in_range?(n)"), less},
		{"the parent is checked after the call", and("in_range?(n) and n > 0"),
			[]string{"expected PositiveInt, got Int", "expected Port, got PositiveInt"}},
		{"an earlier arm proves less than the parent", arms("n < 0"), less},
		{"an earlier arm proves less than the parent, before the rule's negation", negated("n < 0"), less},
		{"an earlier test of a chain proves less than the parent", chain("n < 0"), less},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(source(tc.body))
			if len(errs) != len(tc.want) {
				t.Fatalf("want the errors %q, got %v", tc.want, errs)
			}
			for i, want := range tc.want {
				if !strings.HasSuffix(errs[i].Message, want) {
					t.Errorf("error %d is %q, want it to end %q", i, errs[i].Message, want)
				}
			}
		})
	}
}

// The function is the one the callee names by its declaration: another
// module's rule called through the module, by an imported name or under an
// alias proves the subtypes of that module and of this file.
func TestNarrowing_ACallOfAnotherModulesRuleNarrows(t *testing.T) {
	const mail = `pub fn email?(s: String) -> Bool
    String.contains?(s, "@")
end

pub fn looks_like_email?(s: String) -> Bool
    String.contains?(s, "@")
end

pub subtype Email String
    when email?
end

pub fn send(to: Email) -> Int
    String.length(to)
end
`
	const head = `import mail
import mail.{email? as valid?}

subtype Local String
    when mail.email?
end

fn local(s: Local) -> Int
    String.length(s)
end

`
	for _, tc := range []struct{ name, body string }{
		{"through the module", "    if mail.email?(s) then mail.send(s) else 0"},
		{"under an alias", "    if valid?(s) then mail.send(s) else 0"},
		{"piped under an alias", "    if s |> valid?() then mail.send(s) else 0"},
		{"this file's subtype of that rule", "    if valid?(s) then local(s) + mail.send(s) else 0"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkProjectWithFiles(t, head+"fn f(s: String) -> Int\n"+tc.body+"\nend\n", map[string]string{"mail.nomi": mail})
			expectNoStdlibErrors(t, errs)
		})
	}
	t.Run("another function imported under the rule's name", func(t *testing.T) {
		const src = "import mail\nimport mail.{looks_like_email? as email?}\n\nfn f(s: String) -> Int\n    if email?(s) then mail.send(s) else 0\nend\n"
		_, errs := checkProjectWithFiles(t, src, map[string]string{"mail.nomi": mail})
		expectOnlyError(t, errs, "expected Email, got String")
	})
}

// A subtype whose rule is another file's function is proved where the file
// imports it by name, and the call that proves it is the import's use, so
// the import is no error though no text names the subtype. An import no
// call proves the subtype through is unused.
func TestNarrowing_ACallOfASubtypesRuleUsesItsImport(t *testing.T) {
	files := map[string]string{
		"checks.nomi": `pub fn email?(s: String) -> Bool
    String.contains?(s, "@")
end

pub fn looks_like_email?(s: String) -> Bool
    String.contains?(s, "@")
end

pub subtype Checked String
    when email?
end

pub fn checked(s: Checked) -> Int
    String.length(s)
end
`,
		"mail.nomi": `import checks

pub subtype Email String
    when checks.email?
end

pub fn send(to: Email) -> Int
    String.length(to)
end
`,
		"front.nomi": "pub import mail.{Email}\n",
	}
	const unused = "imported name 'Email' is unused"
	for _, tc := range []struct{ name, imports, body, want string }{
		{"a call that narrows", "import mail.{self, Email}", "if checks.email?(s) then mail.send(s) else 0", ""},
		{"a piped call", "import mail.{self, Email}", "if s |> checks.email?() then mail.send(s) else 0", ""},
		{"under an alias", "import mail.{self, Email as Address}", "if checks.email?(s) then mail.send(s) else 0", ""},
		{"through a re-export", "import mail\nimport front.{Email}", "if checks.email?(s) then mail.send(s) else 0", ""},
		{"under two names", "import mail.{self, Email}\nimport front.{Email as Address}", "if checks.email?(s) then mail.send(s) else 0", ""},
		{"a function that is not the rule", "import mail.{self, Email}", "if checks.looks_like_email?(s) then mail.send(\"a@b\") else 0", unused},
		{"a call that narrows nothing", "import mail.{self, Email}", "if checks.email?(s + \"\") then mail.send(\"a@b\") else 0", unused},
		{"a subtype the function's own file proves", "import mail\nimport checks.{Checked}", "if checks.email?(s) then checks.checked(s) + mail.send(\"a@b\") else 0", "imported name 'Checked' is unused"},
		{"no import by name", "import mail", "if checks.email?(s) then mail.send(s) else 0", "expected Email, got Checked"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := "import checks\n" + tc.imports + "\n\nfn f(s: String) -> Int\n    " + tc.body + "\nend\n"
			fa, errs := checkProjectWithFiles(t, src, files)
			nodes, _ := parser.ParseWithRecovery(lexer.Lex(src))
			removable := len(analysis.FindUnusedImports(fa, nodes))
			if tc.want == "" {
				expectNoStdlibErrors(t, errs)
			} else {
				expectOnlyError(t, errs, tc.want)
			}
			if want := strings.Contains(tc.want, "is unused"); (removable == 1) != want || removable > 1 {
				t.Fatalf("%d imports can be removed; want one: %v", removable, want)
			}
		})
	}
	t.Run("a function that is not the rule proves nothing", func(t *testing.T) {
		src := "import checks\nimport mail.{self, Email}\n\nfn f(s: String, e: Email) -> Int\n    if checks.looks_like_email?(s) then mail.send(s) + mail.send(e) else 0\nend\n"
		_, errs := checkProjectWithFiles(t, src, files)
		expectOnlyError(t, errs, "expected Email, got String")
	})
}

// A file checked against the other files' interfaces, which hold no
// function body, narrows as the program's check from source does: by a
// call of another file's rule, whose subtype the interface declares with
// the rule's name, and by another file's subtype as a pattern.
func TestNarrowing_AnotherFilesSubtypeNarrowsAgainstInterfaces(t *testing.T) {
	p := incrementalProject{name: "another file's subtype", entry: "main", texts: map[string]string{
		"main": `import checks
import mail
import mail.{Email, Shout, email? as valid?}

subtype Local String
    when mail.email?
end

fn local(s: Local) -> Int
    String.length(s)
end

fn by_call(s: String) -> Int
    if valid?(s) then local(s) + mail.send(s) else 0
end

fn by_pattern(s: String) -> Int
    case s
        Email(address) -> mail.send(address) + mail.send(s)
        _              -> 0
    end
end

fn by_import(s: String) -> Int
    if checks.loud?(s) then mail.shout(s) else 0
end

fn by_is(s: String) -> Int
    if s is mail.Email(_) then mail.send(s) else 0
end

fn main()
    dbg by_call("a@b") + by_pattern("a@b") + by_is("a@b") + by_import("A")
end
`,
		"checks": `pub fn loud?(s: String) -> Bool
    String.uppercase(s) == s
end
`,
		"mail": `import checks

pub subtype Shout String
    when checks.loud?
end

pub fn shout(s: Shout) -> Int
    String.length(s)
end

pub fn email?(s: String) -> Bool
    String.contains?(s, "@")
end

pub subtype Email String
    when email?
end

pub fn send(to: Email) -> Int
    String.length(to)
end
`,
	}}
	want, got := interfaceDumps(p, p.texts)
	if want != got {
		t.Fatalf("checked against interfaces differs from a full check:\n%s", dumpDiff(want, got))
	}
	if strings.Contains(want, "expected Email") || strings.Contains(want, "expected Local") || strings.Contains(want, "expected Shout") || strings.Contains(want, "is unused") || strings.Contains(want, "pattern names") {
		t.Fatalf("the program no longer checks, so nothing is compared:\n%s", want)
	}
}
