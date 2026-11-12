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
		name: "a Set or Map key of Regex values declines", kind: "declines",
		fix:    "irbuild: a Regex as a Set element and a Map key (irMapKeyKind), and a list literal of Regex values; rt already compares and hashes one by its pattern",
		cells:  regexp.MustCompile(`^regex × (set|named set|map key|Iter.to_set)$`),
		detail: regexp.MustCompile("retained value domain: Set<Regex>|a ListLit|a MapLit|Type.method: Iter.to_set"),
		src:    "import\n    std::io\n    std::regex.Regex\nend\n\nfn main()\n    m = {" + toRegexLit + " => 1}\n    io.inspect(m)\nend\n",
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
		name: "== on a std stream or connection handle", kind: "should reject",
		fix: "checker, after a language decision: the checker says Reader is not Equatable (`Equatable.equal(r, r)` and `Hashable.hash(r)` are rejected) " +
			"yet `==` and a Set element or Map key accept one, since noEqualityPart's handles to running state are Task, Sender, Receiver, " +
			"Context and Supervisor alone; rt answers no equality for one, so `[r] == [r]` is False (spec §5 *Equality*)",
		cells:  regexp.MustCompile(`^reader × (equality|equality in tuple|equality in list|equality in maybe|set|named set|map key|Iter.to_set)$`),
		detail: regexp.MustCompile("the comparison operator `==`|the matrix expects a rejection|a ListLit|a MapLit|retained value domain: Set<Reader>|Type.method: Iter.to_set"),
		src: `import
    std::io
    std::io.Reader
end

fn main()
    r = Reader.from_text("x")
    io.print("${[r] == [r]}")
end
`,
	},
	{
		name: "a Vector or Map value of Readers declines", kind: "declines",
		fix:    "irbuild: a std stream handle in a Vector or as a Map value, as in a List",
		cells:  regexp.MustCompile(`^reader × (vector|map value|Iter.to_list of vector|Map.put)$`),
		detail: regexp.MustCompile(`a ListLit|a MapLit|retained value domain: Map<String, Reader>`),
		src: `import
    std::io
    std::io.Reader
end

fn main()
    m = {"k" => Reader.from_text("x")}
    io.print("${Map.size(m)}")
end
`,
	},
	{
		name: "a channel of interface values", kind: "declines",
		fix:    "irbuild: an interface value as a channel's element (irConcHandleKind's payload, as Task<Display> needs); channelCall then boxes what is sent",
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
