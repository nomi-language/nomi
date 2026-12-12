package completion

import (
	"regexp"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/std"
)

func TestLiteralBodyAt(t *testing.T) {
	tests := []struct {
		name, src, tag string
		ok             bool
	}{
		{"closed", `x = Date"20` + cursorMark + `"`, "Date", true},
		{"unclosed", `x = Date"20` + cursorMark, "Date", true},
		{"triple opener", `x = Toml"""` + cursorMark, "Toml", true},
		{"raw", "x = Regex`\\d" + cursorMark + "`", "Regex", true},
		{"prompt", `//! assert Date"` + cursorMark + `"`, "Date", true},
		{"plain string", `x = "20` + cursorMark + `"`, "", false},
		{"lowercase", `x = date"20` + cursorMark + `"`, "", false},
		{"after the literal", `x = Date"2026"` + cursorMark, "", false},
		{"in a slot", `x = Date"${y` + cursorMark + `}"`, "", false},
		{"in a comment", `// Date"20` + cursorMark, "", false},
		{"a quote inside a string", `x = "a Date" + Time"` + cursorMark, "Time", true},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			off := strings.Index(tt.src, cursorMark)
			content := strings.Replace(tt.src, cursorMark, "", 1)
			lb, ok := literalBodyAt(content, off)
			if ok != tt.ok || lb.tag != tt.tag {
				t.Fatalf("literalBodyAt = %+v, %v; want tag %q, %v", lb, ok, tt.tag, tt.ok)
			}
		})
	}
}

// Every stdlib type with a `Literal` or `CheckedLiteral` impl documents at
// least one example, so completion has something to offer inside each.
func TestLiteralCompletion_EveryStdlibLiteralTypeHasAnExample(t *testing.T) {
	types := map[string][]string{
		"calendar": {"Date", "Time", "NaiveDateTime", "OffsetDateTime", "DateTime"},
		"regex":    {"Regex"},
		"toml":     {"Toml"},
	}
	for module, names := range types {
		src, ok := std.ReadFile(module)
		if !ok {
			t.Fatalf("no std/%s", module)
		}
		for _, name := range names {
			if !regexp.MustCompile(`(?m)impl Literal for `+name+`(<[^\n]*)?$`).MatchString(string(src)) &&
				!regexp.MustCompile(`(?m)impl CheckedLiteral<[^\n]*> for `+name+`$`).MatchString(string(src)) {
				t.Errorf("std/%s has no Literal or CheckedLiteral impl for %s", module, name)
			}
			if len(docExamples(string(src), name)) == 0 {
				t.Errorf("std/%s documents no %s literal example", module, name)
			}
		}
	}
}

// A `///` line that only mentions the type next to a backtick is prose, not
// a raw typed literal: std/calendar.nomi's "two `Date`s — positive if" once
// offered "s — positive if " as a Date example.
func TestDocExamples_ReadCodeNotProse(t *testing.T) {
	src := strings.Join([]string{
		"/// A day. See `Date`s — positive if `later` is after; write `Date\"2026-05-04\"`.",
		"/// A raw one: `` Date`2026-06-01` ``, and a placeholder `Date\"…\"`.",
		"pub struct Date",
		"    n: Int",
		"end",
		"",
		"impl Date",
		"    /// Number of whole days between two `Date`s — positive if `later` is",
		"    //! assert Date.days_between(Date\"2026-05-04\", Date\"2026-05-07\") == 3",
		"    //! assert try Date\"2026-${m}-04\" == x",
		"    pub fn days_between(a: Date, b: Date) -> Int",
		"        0",
		"    end",
		"end",
	}, "\n")
	got := strings.Join(docExamples(src, "Date"), " | ")
	if want := "2026-05-04 | 2026-06-01 | 2026-05-07"; got != want {
		t.Fatalf("docExamples = %q, want %q", got, want)
	}
}
