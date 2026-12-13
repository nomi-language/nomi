package vmhost

import (
	"regexp"
	"testing"
)

// formatGap is a known break in the rule that formatting keeps meaning
// (format_meaning_test.go), too large to fix where it was found. Each is
// pinned by a minimal reproducer that TestKnownFormatGaps checks: formatting
// it must still fail with kind and a message reason matches. When a fix
// makes the reproducer pass the test fails; delete the entry in the same
// change.
type formatGap struct {
	name string
	// kind is the formatFailure kind the reproducer fails with.
	kind string
	// reason is a regular expression the failure's message matches. The
	// fuzz target and TestFormatKeepsMeaning excuse an input whose every
	// failure matches some gap's kind and reason.
	reason string
	src    string
}

var knownFormatGaps = []formatGap{
	{
		// The parser takes an `else` that starts the next line for a
		// binding of any pattern but a name, since a name always matches
		// and that `else` is an enclosing `if`'s (atBindingElse). A name in
		// parentheses reads as a pattern there. The formatter drops the
		// parentheses, as it does around every parenthesized name in a
		// pattern, and where the value's layout keeps the `else` on a line
		// of its own, that `else` is then no part of the binding. The
		// checker rejects the source: the pattern always matches.
		name:   "a parenthesized name bound with an else on the next line",
		kind:   "meaning",
		reason: "the formatted text does not parse: .*unexpected `else`",
		src:    "fn f(o: Option<Int>) -> Int\n    (n) =\n        o\n        |> Option.map(fn x -> x)\n    else\n        return 1\n    end\n\n    n\nend\n",
	},
	{
		// The formatter drops the parentheses around a literal and a
		// negated literal, but decides whether a call's arguments fit on
		// its line while they are still there. A line that fits only
		// without them is broken, with an inline `if` made a block, and
		// the next format, which measures the text without them, joins it
		// again.
		name:   "redundant parentheses that push a line past the width",
		kind:   "idempotence",
		reason: "changes it again, first at line \\d+: .* became `.*if .* then .* else ",
		src:    "fn peeking_shell(tick_rather_long_rather_long_rather_long_rather_long: Int) -> Int\n    move((140), if (far?(tick_rather_long_rather_long_rather_long_rather_long)) then -(50) else -(125))\nend\n",
	},
}

func (gap *formatGap) matches(f formatFailure) bool {
	return gap.kind == f.kind && regexp.MustCompile(gap.reason).MatchString(f.msg)
}

// knownFormatGapFor is the known gap every one of failures matches, or nil.
func knownFormatGapFor(failures []formatFailure) *formatGap {
	var found *formatGap
	for _, f := range failures {
		var match *formatGap
		for i := range knownFormatGaps {
			gap := &knownFormatGaps[i]
			if gap.matches(f) {
				match = gap
				break
			}
		}
		if match == nil {
			return nil
		}
		found = match
	}
	return found
}

// TestKnownFormatGaps holds each known gap's reproducer to its gap.
func TestKnownFormatGaps(t *testing.T) {
	for _, gap := range knownFormatGaps {
		t.Run(gap.name, func(t *testing.T) {
			o := checkFormat(t.TempDir(), gap.src, true)
			if o.parsed == 0 {
				t.Fatalf("the reproducer does not parse:\n%s", gap.src)
			}
			for _, f := range o.failures {
				if gap.matches(f) {
					return
				}
			}
			if len(o.failures) == 0 {
				t.Fatalf("formatting this reproducer keeps its meaning now; remove %s from knownFormatGaps:\n%s", gap.name, gap.src)
			}
			t.Fatalf("the reproducer fails another way; want %s matching %q:\n%s", gap.kind, gap.reason, o.describe(gap.src))
		})
	}
}
