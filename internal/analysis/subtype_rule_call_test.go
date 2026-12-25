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
		{"a parent the same condition checks", "    if n > 0 and even?(n) then even_positive(n) else 0", "expected EvenPositive, got Even and Twin"},
		{"a validated type, which is a new type", "    if lower?(t) then tag(t) else 0", "expected Tag, got Lower"},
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
