package analysis_test

import (
	"strings"
	"testing"
)

// A call of a subtype's rule narrows (spec §4 *Narrowing*). When a
// subtype's rule is a function's name, a call of that function on a
// parameter or local binding proves, where it is true, that the binding is
// every subtype of its base whose rule is that function and whose parents
// its type already gives it. Each body is ruleCallSource's.

const ruleCallDecls = `fn is_even(n: Int) -> Bool
    Int.remainder(n, 2) == 0
end

fn is_even_too(n: Int) -> Bool
    is_even(n)
end

fn is_lower(s: String) -> Bool
    String.lowercase(s) == s
end

fn is_short<T>(xs: List<T>) -> Bool
    List.length(xs) < 3
end

subtype Even Int when is_even

subtype Twin Int when is_even

subtype EvenPositive PositiveInt when is_even

subtype Written Int when fn n -> is_even(n)

subtype Lower String when is_lower

subtype Short<T> List<T> when is_short

type Tag String when is_lower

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
		{"a direct call", "    if is_even(n) then half(n) else 0"},
		{"a piped call", "    if n |> is_even() then half(n) else 0"},
		{"every subtype with that rule", "    if is_even(n) then half(n) + twin(n) + both(n) else 0"},
		{"an early return", "    if not is_even(n) then return 0\n    half(n)"},
		{"the right operand of and", "    if is_even(n) and half(n) > 2 then 1 else 0"},
		{"a case without a subject", "    case\n        is_even(n) -> half(n)\n        _          -> 0\n    end"},
		{"a guard", "    case n\n        _ when is_even(n) -> half(n)\n        _                 -> 0\n    end"},
		{"a lambda's parameter", "    [n] |> Iter.map(fn k -> if is_even(k) then half(k) else 0) |> Iter.sum()"},
		{"a parent the binding's type gives", "    if is_even(p) then even_positive(p) else 0"},
		{"a parent a check gave", "    if n <= 0 then return 0\n    if is_even(n) then even_positive(n) else 0"},
		{"a String", "    if is_lower(t) then lower(t) else 0"},
		{"a generic subtype", "    if is_short(xs) then short(xs) else 0"},
		{"with another fact", "    if is_even(n) and n != 0 then half(n) + 100 / n else 0"},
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
		{"where it is false", "    if is_even(n) then 0 else half(n)", "expected Even, got Int"},
		{"past a call that is true", "    if is_even(n) then return 0\n    half(n)", "expected Even, got Int"},
		{"a function that calls the rule", "    if is_even_too(n) then half(n) else 0", "expected Even, got Int"},
		{"the rule through a name", "    rule = is_even\n    if rule(n) then half(n) else 0", "expected Even, got Int"},
		{"a lambda rule written out", "    if Int.remainder(n, 2) == 0 then half(n) else 0", "expected Even, got Int"},
		{"a subtype whose rule is a lambda that calls it", "    if is_even(n) then written(n) else 0", "expected Written, got Even and Twin"},
		{"an argument that is no binding", "    if is_even(n + 0) then half(n) else 0", "expected Even, got Int"},
		{"a parent the binding is not", "    if is_even(n) then even_positive(n) else 0", "expected EvenPositive, got Even and Twin"},
		{"a parent the same condition checks", "    if n > 0 and is_even(n) then even_positive(n) else 0", "expected EvenPositive, got Even and Twin"},
		{"a validated type, which is a new type", "    if is_lower(t) then tag(t) else 0", "expected Tag, got Lower"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(ruleCallSource(tc.body))
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// The function is the one the callee names by its declaration: another
// module's rule called through the module, by an imported name or under an
// alias proves the subtypes of that module and of this file.
func TestNarrowing_ACallOfAnotherModulesRuleNarrows(t *testing.T) {
	const mail = `pub fn is_email(s: String) -> Bool
    String.contains(s, "@")
end

pub fn looks_like_email(s: String) -> Bool
    String.contains(s, "@")
end

pub subtype Email String when is_email

pub fn send(to: Email) -> Int
    String.length(to)
end
`
	const head = `import mail
import mail.{is_email as valid}

subtype Local String when mail.is_email

fn local(s: Local) -> Int
    String.length(s)
end

`
	for _, tc := range []struct{ name, body string }{
		{"through the module", "    if mail.is_email(s) then mail.send(s) else 0"},
		{"under an alias", "    if valid(s) then mail.send(s) else 0"},
		{"piped under an alias", "    if s |> valid() then mail.send(s) else 0"},
		{"this file's subtype of that rule", "    if valid(s) then local(s) + mail.send(s) else 0"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkProjectWithFiles(t, head+"fn f(s: String) -> Int\n"+tc.body+"\nend\n", map[string]string{"mail.nomi": mail})
			expectNoStdlibErrors(t, errs)
		})
	}
	t.Run("another function imported under the rule's name", func(t *testing.T) {
		const src = "import mail\nimport mail.{looks_like_email as is_email}\n\nfn f(s: String) -> Int\n    if is_email(s) then mail.send(s) else 0\nend\n"
		_, errs := checkProjectWithFiles(t, src, map[string]string{"mail.nomi": mail})
		expectOnlyError(t, errs, "expected Email, got String")
	})
}

// A file checked against the other files' interfaces, which hold no
// function body, narrows as the program's check from source does: by a
// call of another file's rule, whose subtype the interface declares with
// the rule's name, and by another file's subtype as a pattern.
func TestNarrowing_AnotherFilesSubtypeNarrowsAgainstInterfaces(t *testing.T) {
	p := incrementalProject{name: "another file's subtype", entry: "main", texts: map[string]string{
		"main": `import mail
import mail.{Email, is_email as valid}

subtype Local String when mail.is_email

fn local(s: Local) -> Int
    String.length(s)
end

fn by_call(s: String) -> Int
    if valid(s) then local(s) + mail.send(s) else 0
end

fn by_pattern(s: String) -> Int
    case s
        Email(address) -> mail.send(address) + mail.send(s)
        _              -> 0
    end
end

fn by_is(s: String) -> Int
    if s is mail.Email(_) then mail.send(s) else 0
end

fn main()
    dbg by_call("a@b") + by_pattern("a@b") + by_is("a@b")
end
`,
		"mail": `pub fn is_email(s: String) -> Bool
    String.contains(s, "@")
end

pub subtype Email String when is_email

pub fn send(to: Email) -> Int
    String.length(to)
end
`,
	}}
	want, got := interfaceDumps(p, p.texts)
	if want != got {
		t.Fatalf("checked against interfaces differs from a full check:\n%s", dumpDiff(want, got))
	}
	if strings.Contains(want, "expected Email") || strings.Contains(want, "expected Local") || strings.Contains(want, "pattern names") {
		t.Fatalf("the program no longer checks, so nothing is compared:\n%s", want)
	}
}
