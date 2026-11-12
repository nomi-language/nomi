package vmhost

import (
	"regexp"
	"testing"
)

// typeOpGap is a failure of the type × operation grid (type_ops_test.go):
// the cells of one cause, and a minimal reproducer of it.
type typeOpGap struct {
	name string
	// kind is what the cells and the reproducer do: "declines" (the
	// builder declines), "panics", "untyped", "crash", "wrong output" (the
	// run traps or prints the wrong thing), "should reject" (the checker
	// accepts a program it should reject: the reproducer is accepted, and
	// the cells then fail however they do), or "should accept" (the checker
	// rejects a program it should accept).
	kind string
	// fix says where the fix belongs.
	fix string
	// cells matches the names of the cells the gap excuses.
	cells *regexp.Regexp
	// detail matches the outcome's detail, in the cells and the
	// reproducer: for a decline, the builder's reason.
	detail *regexp.Regexp
	// src is the reproducer: a program with a `fn main` that runs, its
	// asserts holding, once the gap is fixed; for "should reject", one the
	// checker should reject.
	src string
}

// A Regex typed literal, which a Go raw string cannot hold.
const toRegexLit = "Regex`a+b`"

// knownTypeOpGaps are the grid's failures. A fix removes its entry in the
// same change.
var knownTypeOpGaps = []typeOpGap{
	{
		name: "== on a tuple holding a marker value", kind: "declines",
		fix:    "irbuild: compare a marker type's value inside a tuple",
		cells:  regexp.MustCompile(`^(std marker|std marker TimedOut|user marker) × equality in tuple$`),
		detail: regexp.MustCompile("the comparison operator `==`"),
		src: `import std::channels.ChannelClosed

fn main()
    if (ChannelClosed, 1) == (ChannelClosed, 1) then
        Unit
    else
        todo
    end
end
`,
	},
	{
		name: "== on a tuple holding a Range", kind: "declines",
		fix:    "irbuild: compare a Range inside a tuple",
		cells:  regexp.MustCompile(`^range × equality in tuple$`),
		detail: regexp.MustCompile("the comparison operator `==`"),
		src: `fn main()
    if (1..4, 1) == (1..4, 1) then
        Unit
    else
        todo
    end
end
`,
	},
	{
		name: "Regex equality and hashing decline", kind: "declines",
		fix:    "irbuild and rt: equality and a hash for a Regex, which has equality (spec §5 *Equality*)",
		cells:  regexp.MustCompile(`^regex × (equality|equality in tuple|generic equatable|hash|set|named set|map key|Iter.to_set)$`),
		detail: regexp.MustCompile("the comparison operator `==`|Type.method: (Hashable.hash|Iter.to_set)|retained value domain: Set<Regex>|a ListLit|a MapLit"),
		src:    "import std::regex.Regex\n\nfn main()\n    if " + toRegexLit + " == " + toRegexLit + " then\n        Unit\n    else\n        todo\n    end\nend\n",
	},
	{
		name: "[r] == [r] is False for a Regex", kind: "wrong output",
		fix:    "rt: a Regex inside a container compares by value",
		cells:  regexp.MustCompile(`^regex × equality in (list|maybe)$`),
		detail: regexp.MustCompile("assertion failed"),
		src: "import\n    std::assertions.AssertionFailure\n    std::regex.Regex\nend\n\nfn main() -> Result<Unit, AssertionFailure>\n" +
			"    assert [" + toRegexLit + "] == [" + toRegexLit + "]\n    Ok(Unit)\nend\n",
	},
	{
		name: "Vector<Unit> declines", kind: "declines",
		fix:    "irbuild: Vector<Unit> in the value domain, as List<Unit> is",
		cells:  regexp.MustCompile(`^unit × (vector|Iter.to_list of vector)$`),
		detail: regexp.MustCompile(`outside the (retained )?value domain: Vector<Unit>`),
		src: `import std::io

fn main()
    xs: Vector<Unit> = [Unit]
    io.inspect(xs)
end
`,
	},
	{
		name: "a Vector of a host type's values declines", kind: "declines",
		fix:    "irbuild: a Vector literal of Sender, Receiver or Regex values",
		cells:  regexp.MustCompile(`^(sender|receiver|regex) × (vector|Iter.to_list of vector)$`),
		detail: regexp.MustCompile(`a ListLit`),
		src:    "import\n    std::io\n    std::regex.Regex\nend\n\nfn main()\n    xs = Vector[" + toRegexLit + "]\n    io.inspect(xs)\nend\n",
	},
	{
		name: "a Sender or Receiver in a std container or an enum payload", kind: "declines",
		fix:    "irbuild: a channel half as a type argument (Maybe, Result, List, Map, Channel, a user enum's payload)",
		cells:  regexp.MustCompile(`^(sender|receiver) × `),
		detail: regexp.MustCompile(`(Sender|Receiver)<Int>|a type name in value position: (Some|Ok)|a ListLit|a MapLit|Type.method: (Receiver.receive|Wrap.Has|Iter.find)|retained value domain: Wrap`),
		src: `import
    std::io
    std::channels.Channel
end

fn main()
    ch = Channel.buffered<Int>(1)
    m = Some(ch.sender)
    io.print("${m is Some(_)}")
end
`,
	},
	{
		name: "a channel of interface values", kind: "declines",
		fix:    "irbuild: Channel.buffered at an interface type",
		cells:  regexp.MustCompile(`^(display value|user interface value) × (channel|channel across tasks)$`),
		detail: regexp.MustCompile(`Type.method: Channel.buffered`),
		src: `import
    std::io
    std::channels.{Channel, Receiver, Sender}
end

fn main()
    ch = Channel.buffered<Display>(1)
    _ = Sender.send(ch.sender, 7)
    io.print(Display.to_string(Receiver.receive(ch.receiver)!))
end
`,
	},
	{
		name: "a task whose result is an interface value", kind: "declines",
		fix:    "irbuild: Task<Display> in the value domain",
		cells:  regexp.MustCompile(`^(display value|user interface value) × task result$`),
		detail: regexp.MustCompile(`outside the value domain: Task<(Display|Named)>`),
		src: `import
    std::io
    std::tasks.Task
end

fn main()
    d = concurrent
        t = Task.spawn(fn -> (7 as Display))
        Task.await(t)
    end
    io.print(Display.to_string(d))
end
`,
	},
	{
		name: "Maybe.with_default at an interface type", kind: "declines",
		fix:    "irbuild: a std generic function instantiated at an interface type",
		cells:  regexp.MustCompile(`^(display value|user interface value) × Iter.find$`),
		detail: regexp.MustCompile(`Type.method: Maybe.with_default`),
		src: `import std::io

fn main()
    d = Some((7 as Display)) |> Maybe.with_default((8 as Display))
    io.print(Display.to_string(d))
end
`,
	},
	{
		name: "interpolating an `as Display` value", kind: "declines",
		fix:    "irbuild: interpolate an interface value through its Display",
		cells:  regexp.MustCompile(`^display value × interpolation$`),
		detail: regexp.MustCompile(`an interpolation of .*which no Display rendering reaches`),
		src: `import std::io

fn main()
    io.print("<${(7 as Display)}>")
end
`,
	},
	{
		name: "Hashable.hash of a value holding a function", kind: "should reject",
		fix:    "checker: Hashable.hash's bound needs equality, which a Maybe, List or tuple holding a function lacks (spec §5 *Hashing and keys*)",
		cells:  regexp.MustCompile(`^(maybe closure|list fn|tuple with fn) × hash$`),
		detail: regexp.MustCompile(`Type.method: Hashable.hash`),
		src: `fn inc(n: Int) -> Int
    n + 1
end

fn main()
    _ = Hashable.hash([inc])
end
`,
	},
}

// knownTypeOpGapFor is the gap that excuses c's outcome o, or nil.
func knownTypeOpGapFor(c toCell, o mxOutcome) *typeOpGap {
	for i := range knownTypeOpGaps {
		g := &knownTypeOpGaps[i]
		kind := g.kind
		switch kind {
		case "should reject":
			// The checker accepts it, so the builder or the run fails it
			// however it does.
			kind = o.class
		case "should accept":
			kind = "unexpected rejection"
		}
		if kind == o.class && g.cells.MatchString(c.name()) && g.detail.MatchString(o.detail) {
			return g
		}
	}
	return nil
}

// typeOpOutcome checks and runs src with no expectation of it: "rejected"
// with the checker's text, a lowering failure, a crash, "wrong output" for
// a run that traps, or "ok".
func typeOpOutcome(dir, src string) mxOutcome {
	var p *Program
	lo := checkLowersKeeping(dir, src, &p)
	if !lo.accepted {
		return mxOutcome{class: "rejected", detail: lo.rejection}
	}
	if o, done := mxCheckOutcome(lo, "", "", ""); done {
		return o
	}
	plan := mxPlan(p)
	if plan.main == nil {
		return mxOutcome{class: "crash", detail: "nothing ran: main is not retained"}
	}
	if o, done := mxRunFailure(runOnce(p, plan, dir, nil)); done {
		return o
	}
	return mxOutcome{class: "ok"}
}

// TestKnownTypeOpGaps holds each knownTypeOpGaps reproducer to its kind:
// it fails the way the gap says, with a detail the gap matches. When one
// stops failing that way, the gap is fixed: remove the entry.
func TestKnownTypeOpGaps(t *testing.T) {
	t.Setenv("NOMI_DEBUG_LOWERING", "1")
	for _, g := range knownTypeOpGaps {
		t.Run(g.name, func(t *testing.T) {
			o := typeOpOutcome(t.TempDir(), g.src)
			switch g.kind {
			case "should reject":
				if o.class == "rejected" {
					t.Fatalf("the checker rejects the reproducer of %s now; if that is the fix (%s), remove the entry:\n%s\n%s",
						g.name, g.fix, numbered(g.src), o.detail)
				}
				return
			case "should accept":
				if o.class != "rejected" || !g.detail.MatchString(o.detail) {
					t.Fatalf("the checker no longer rejects the reproducer of %s with %s; if that is the fix (%s), remove the entry:\n%s\n%s",
						g.name, g.detail, g.fix, numbered(g.src), o.detail)
				}
				return
			}
			if o.class != g.kind || !g.detail.MatchString(o.detail) {
				t.Fatalf("the reproducer of %s is %s now, not %s matching %s; if it is fixed (%s), remove the entry:\n%s\n%s",
					g.name, o.class, g.kind, g.detail, g.fix, numbered(g.src), o.detail)
			}
		})
	}
}
