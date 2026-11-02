package vmhost

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/rotation"
)

// loweringGap is a program shape the front end accepts and the IR builder
// declines: a known break in the rule that an accepted program lowers. Each
// is pinned by a minimal reproducer that TestKnownLoweringGaps checks: the
// front end must accept it and the lowering must decline it with reason.
// When a fix makes the reproducer lower, or makes the front end reject it,
// the test fails; delete the entry, and the generator's avoidance that
// names it (lowering_gen_test.go), in the same change.
type loweringGap struct {
	name string
	// fix says where the fix belongs: the checker, when the program
	// should be rejected or the checker records types the builder cannot
	// read, or the builder, when the program should run.
	fix string
	// reason is a substring of the builder's reason for the reproducer's
	// decline (NOMI_DEBUG_LOWERING), or of the panic's message and stack
	// when panics is set. The fuzz target skips a decline whose every reason matches
	// some gap's, and a panic whose message matches a panicking gap's.
	reason string
	// panics marks a gap where the compiler panics instead of declining.
	panics bool
	// alsoSkip are other reasons the same cause declines with, in other
	// shapes the fuzzer finds; the fuzz target skips them too.
	alsoSkip []string
	// noSkip marks a reason the builder derives from the node alone
	// (declineReason: "a named argument", "a ListLit", "qualified call,
	// Type.method: Iter.map"), which unrelated declines share, or a panic
	// text any lint violation of its kind shares. The fuzz target does not
	// excuse a decline or a panic by it, so a new cause behind the same node
	// still fails there.
	noSkip bool
	src    string
}

var knownLoweringGaps = []loweringGap{
	{
		name: "gapStdOpaqueDistinctAsDisplayArgument",
		fix: "builder: a std opaque distinct type (`Duration`) passed where a `Display` value is " +
			"expected declines at the call, while an Int or a program's own type with an " +
			"`impl Display` lowers; boxing the shared std module's type into the existential " +
			"has no path",
		reason: "a direct call's operand: show",
		noSkip: true,
		src: `import std/duration.Duration

fn show(v: Display) -> String {
    "${v}"
}

fn main() {
    dbg show(Duration.milliseconds(5))
}
`,
	},
	{
		name: "gapStdInterfaceSignatureNameShadowed",
		fix: "builder: a std interface whose signature names a type the program also declares " +
			"(`ToJson`'s `Json`, in a file with its own `struct Json`) is refused as a value " +
			"(stdprogiface.go: \"std interface signature\"), so a binding, field or parameter " +
			"of that interface declines; resolving the signature in std's own scope would lower it",
		reason: "a binding annotation outside the retained value domain",
		noSkip: true,
		src: `import std/json.ToJson

struct Json {
    raw: String
}

fn main() {
    j = Json{raw: "x"}
    x: ToJson = 5
    dbg j.raw
    dbg ToJson.to_json(x)
}
`,
	},
	{
		name: "gapStructFieldOfAModuleQualifiedStdInterface",
		fix: "builder: a struct field typed by a std interface written through its module " +
			"(`db: sql.Conn`) declines at the literal, while the same field written `Conn` " +
			"(imported by name) lowers, and so does a binding annotated `sql.Conn`; an " +
			"application struct with such a field declines its `boot`",
		reason: "a struct literal: Holder",
		noSkip: true,
		src: `import std/sql
import std/sql_testing.Fake

struct Holder {
    db: sql.Conn
}

fn main() {
    h = Holder{db: Fake.new()}
    sql.close_quietly(h.db)
}
`,
	},
	{
		name: "gapStructLiteralThroughAnAliasOfAnImportedStruct",
		fix: "builder: a struct literal written through a `typealias` whose target is another " +
			"file's struct (`shapes.P{x: 1}`, `pub typealias P g.Pt`) declines; the literal " +
			"through an alias of a struct in the alias's own file lowers. Across modules the " +
			"checker also refuses the qualified alias as a type (`unknown type`)",
		reason: "a struct literal: shapes.P",
		noSkip: true,
		src: `// FILE: main.nomi
import shapes

fn main() {
    dbg shapes.P{x: 1}
}
// FILE: shapes.nomi
import geom as g

pub typealias P g.Pt
// FILE: geom.nomi
pub struct Pt {
    x: Int
}
`,
	},
}

// knownGapFor is the known gap every one of reasons matches, or nil.
func knownGapFor(reasons []string) *loweringGap {
	var found *loweringGap
	for _, r := range reasons {
		var match *loweringGap
		for i := range knownLoweringGaps {
			gap := &knownLoweringGaps[i]
			if gap.panics || gap.noSkip {
				continue
			}
			for _, want := range append([]string{gap.reason}, gap.alsoSkip...) {
				if strings.Contains(r, want) {
					match = gap
				}
			}
			if match != nil {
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

// knownPanicFor is the known panicking gap whose reason the panic's message
// or stack holds, or nil.
func knownPanicFor(internal string) *loweringGap {
	for i := range knownLoweringGaps {
		if knownLoweringGaps[i].panics && !knownLoweringGaps[i].noSkip && strings.Contains(internal, knownLoweringGaps[i].reason) {
			return &knownLoweringGaps[i]
		}
	}
	return nil
}

// TestKnownLoweringGaps holds each known gap's reproducer to its gap: the
// front end accepts it and the lowering declines it for the recorded
// reason.
func TestKnownLoweringGaps(t *testing.T) {
	t.Setenv("NOMI_DEBUG_LOWERING", "1")
	for _, gap := range knownLoweringGaps {
		t.Run(gap.name, func(t *testing.T) {
			o := checkLowers(t.TempDir(), gap.src)
			switch {
			case !o.accepted:
				t.Fatalf("the front end rejects this reproducer now; if that is the fix (%s), "+
					"remove the gap and the generator's avoidance of it:\n%s\n%s", gap.fix, gap.src, o.rejection)
			case gap.panics:
				if !strings.Contains(o.internal, gap.reason) {
					t.Fatalf("this reproducer no longer panics with %q; if it is fixed, remove %s:\n%s\npanic: %s\ndeclines: %v",
						gap.reason, gap.name, gap.src, o.internal, o.declines)
				}
				return
			case o.internal != "":
				t.Fatalf("the compiler panics:\n%s", o.internal)
			case len(o.unplaced) > 0:
				t.Fatalf("a decline names no cause or no position:\n%s", o.describe(gap.src))
			case len(o.declines) == 0:
				t.Fatalf("this reproducer lowers now; remove %s from knownLoweringGaps and the generator's "+
					"avoidance of it:\n%s", gap.name, gap.src)
			}
			for _, r := range o.reasons {
				if !strings.Contains(r, gap.reason) {
					t.Fatalf("the reproducer declines for another reason: %s\nwant one containing %q", r, gap.reason)
				}
			}
		})
	}
}

// TestFrontEndAcceptsSoItLowers checks every generated program, and every
// program a corpus file embeds for std/compiler to run, under plain
// `go test`: each one the front end accepts must lower, with no known gap
// excused. The generator steers clear of the known gaps, so a decline here
// is a new cause, or a gap a change re-opened. The corpus files, the tour
// blocks and the spec's programs are held to the same rule where they run
// (TestTestCommand_VMCorpus, TestTourDoctests, TestSpecPrograms); the fuzz
// target starts from all of them.
func TestFrontEndAcceptsSoItLowers(t *testing.T) {
	t.Setenv("NOMI_DEBUG_LOWERING", "1")
	inputs := generatedPrograms()
	for _, s := range corpusSeeds(t) {
		if strings.Contains(s.name, "#") {
			inputs = append(inputs, s)
		}
	}
	accepted := 0
	for _, in := range inputs {
		o := checkLowers(t.TempDir(), in.src)
		if o.accepted && strings.HasPrefix(in.name, "gen/") {
			accepted++
		}
		if o.failed() {
			t.Errorf("%s: %s", in.name, o.describe(in.src))
		}
	}
	// Most generated programs check; a generator change that broke that
	// would leave this test checking nothing.
	if accepted < generatedCount*3/4 {
		t.Errorf("the front end accepts %d of %d generated programs; the generator should produce mostly well-typed programs", accepted, generatedCount)
	}
}

// TestFrontEndAcceptsSoItLowersRotating checks generatedCount generated
// programs beside the fixed ones TestFrontEndAcceptsSoItLowers checks, from
// a start seed that changes every UTC day (internal/rotation), so each day
// checks different programs. NOMI_GEN_SEED pins the start; a failure names
// the program's seed and the command that checks exactly that program.
func TestFrontEndAcceptsSoItLowersRotating(t *testing.T) {
	t.Setenv("NOMI_DEBUG_LOWERING", "1")
	set := rotation.For(t, "./vmhost", generatedCount)
	accepted := 0
	for _, seed := range set.Seeds() {
		in := generatedProgram(int(seed))
		o := checkLowers(t.TempDir(), in.src)
		if o.accepted {
			accepted++
		}
		if o.failed() {
			t.Errorf("%s: %s%s", in.name, set.Failure(seed), o.describe(in.src))
		}
	}
	if set.Count >= 20 && accepted < set.Count*3/4 {
		t.Errorf("the front end accepts %d of %d generated programs; the generator should produce mostly well-typed programs", accepted, set.Count)
	}
}
