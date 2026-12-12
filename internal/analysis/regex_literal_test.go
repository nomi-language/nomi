package analysis_test

import (
	"strings"
	"testing"
)

// literalTypeOf is the type the checker gives expr, read off the mismatch it
// reports when expr is bound to an Int.
func literalTypeOf(t *testing.T, expr string) string {
	t.Helper()
	src := "import std::regex.Regex\n\nfn f(w: String) -> Unit\n  a: Int = " + expr + "\n  _ = a\nend\n"
	for _, e := range checkTypedLiteralSource(src) {
		if _, got, found := strings.Cut(e.Message, ", got "); found {
			return got
		}
	}
	t.Fatalf("%s: binding it to an Int reported no mismatch", expr)
	return ""
}

// A Regex literal's type names its capture groups, computed from a fixed
// pattern; a regex compiled while the program runs lists them.
func TestRegexLiteral_TypeNamesItsCaptureGroups(t *testing.T) {
	for _, tc := range []struct{ expr, want string }{
		{"Regex`\\d+`", "Regex<Unit>"},
		{"Regex`v(\\d+)`", "Regex<String>"},
		{"Regex\"a(b)?c\"", "Regex<Option<String>>"},
		{"Regex`(\\d+)-(\\w+)?`", "Regex<(String, Option<String>)>"},
		{"Regex\"(a)|(b)\"", "Regex<(Option<String>, Option<String>)>"},
		{"Regex\"(a)+(b)*\"", "Regex<(String, Option<String>)>"},
		{"Regex\"(?:(a))?(b)\"", "Regex<(Option<String>, String)>"},
		{"Regex\"((a)?)\"", "Regex<(String, Option<String>)>"},
		{"Regex`(?P<year>\\d{4})-(?P<month>\\d\\d)?`", "Regex<{year: String, month: Option<String>}>"},
		{"Regex`(?P<year>\\d{4})`", "Regex<{year: String}>"},
		{"Regex`(?P<key>\\w+)=(\\w+)`", "Regex<(String, String)>"},
		// A name a field cannot have, or a keyword, makes a tuple.
		{"Regex`(?P<Key>\\w+)=(?P<value>\\w+)`", "Regex<(String, String)>"},
		{"Regex`(?P<fn>\\w+)=(?P<value>\\w+)`", "Regex<(String, String)>"},
		// A double-quoted literal with no interpolation is computed too.
		{"Regex\"(\\\\d+)-(x)?\"", "Regex<(String, Option<String>)>"},
		// An interpolated literal's groups are known only when it runs.
		{"Regex\"(${w})\"", "Result<Regex<List<Option<String>>>, String>"},
		{"Regex.compile(\"(a)\")", "Result<Regex<List<Option<String>>>, String>"},
		// An invalid pattern keeps the handler's Ok type; the literal is a
		// compile error when the program lowers.
		{"Regex\"(\"", "Regex<List<Option<String>>>"},
	} {
		if got := literalTypeOf(t, tc.expr); got != tc.want {
			t.Errorf("%s is a %s, want %s", tc.expr, got, tc.want)
		}
	}
}

// The capture type flows through String.captures and captures_all, and a
// function that does not read groups takes a Regex of any capture type.
func TestRegexLiteral_CapturesAnswerTheCaptureType(t *testing.T) {
	src := "import std::regex.Regex\n\n" +
		"fn first<C>(re: Regex<C>, text: String) -> Option<C>\n" +
		"  String.captures(text, re)\n" +
		"end\n\n" +
		"fn f() -> Unit\n" +
		"  a: Option<(String, Option<String>)> = String.captures(\"x\", Regex`(\\w)(\\d)?`)\n" +
		"  b: List<{key: String, value: String}> = String.captures_all(\"a=1\", Regex`(?P<key>\\w)=(?P<value>\\d)`)\n" +
		"  c: Option<String> = first(Regex`(\\d)`, \"1\")\n" +
		"  d: Option<List<Option<String>>> = String.captures(\"x\", must Regex.compile(\"(x)\"))\n" +
		"  e: Bool = String.contains?(\"x\", Regex\"(x)\") and String.contains?(\"x\", must Regex.compile(\"x\"))\n" +
		"  g: String = Regex.pattern(Regex\"(?P<n>x)\")\n" +
		"  _ = (a, b, c, d, e, g)\n" +
		"end\n"
	if errs := checkTypedLiteralSource(src); len(errs) != 0 {
		t.Fatalf("the capture types are rejected: %v", errs)
	}
	for _, mistyped := range []string{
		"  a: Option<(String, String)> = String.captures(\"x\", Regex`(\\w)(\\d)?`)\n",
		"  a: Option<List<Option<String>>> = String.captures(\"x\", Regex`(\\w)`)\n",
		"  a: Option<String> = String.captures(\"x\", must Regex.compile(\"(x)\"))\n",
	} {
		src := "import std::regex.Regex\n\nfn f() -> Unit\n" + mistyped + "  _ = a\nend\n"
		if errs := checkTypedLiteralSource(src); len(errs) == 0 {
			t.Errorf("%q is admitted", strings.TrimSpace(mistyped))
		}
	}
}

// A Regex's capture type is phantom, so asking for Display or Debug of a
// Regex<C> does not ask for them of C (a struct or Unit has no Display).
func TestRegexLiteral_DisplayDoesNotDemandTheCaptureType(t *testing.T) {
	src := "import std::regex.Regex\n\nfn f() -> String\n" +
		"  Regex.to_string(Regex\"x\") + Display.to_string(Regex\"(?P<a>x)\") + \"${Regex\"(?P<b>y)\"}\"\n" +
		"end\n"
	if errs := checkTypedLiteralSource(src); len(errs) != 0 {
		t.Fatalf("displaying a regex is rejected: %v", errs)
	}
}
