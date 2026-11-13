package rt

import "math"

// Nomi's `Range<T>` — and like set.go, the point is how little of it there is.
//
// # A Range is three fields and no algorithm
//
// std/ranges.nomi:24 declares
//
//	pub opaque struct Range<T> where T: Comparable {
//	  start: T
//	  end: Maybe<T>
//	  inclusive: Bool
//	}
//
// and a range literal desugars to exactly that:
// `ranges.Range{start, end: Some(e) | None, inclusive}` and nothing else. Every
// operation over it — `contains`, `is_bounded`, `known_count`, `each_while` — is
// an ordinary Nomi body over those three fields plus one interface method on the
// element type. So there is no interval tree here, no normalization, and no
// representation decision beyond field-for-field transcription.
//
// The Go type has to exist here for set.go's reason, unchanged: a `*typeDef`
// reached from two generated packages must render to the same Go type text in
// every one of them (internal/irbuild/stdprelude.go's packageNeutral), so
// `Range<Int>` cannot be a per-package generated struct.
//
// # The dictionary is an argument, which is why the `where` clause is not a wall
//
// `Range<T>`'s declaration carries `where T: Comparable`, and
// `impl Iter for Range<T>` carries `where T: Discrete`. Neither is resolved
// here. Every function below takes the element's interface methods as plain Go
// funcs, assembled by the caller at each call site from the element's static
// kind — exactly as map.go and set.go take `hash, eq`, and for the same reason:
// the caller knows the element type, so it can build the function rather than
// look it up at run time.
//
// That makes a bound on a std type no harder than a bound on a std function.
// A `where T: Comparable` on a std function is discharged at the call site by
// the concrete type argument (internal/irbuild/iterext.go's iterMaxArity
// header), and nothing about a type changes that. Ranges over Int, Codepoint,
// Decimal, String and Float all reach here with a concrete element type.
//
// The methods each function needs, and no function takes one it does not use:
//
//	cmp   Comparable.compare        contains?, known_count, each_while, step_by
//	next  Discrete.next             each_while
//	steps Discrete.steps_between    known_count
//	step  Steppable.step_by         step_by
//
// `is_bounded` takes none, which is the observable half of "a Range value needs no
// dictionary at all": it is `case r.end` and nothing more.
//
// # Every function here is std's own body with the recursion flattened
//
// The rule set.go states applies unchanged, and for a Range the thing that must
// be preserved exactly is the boundary behaviour, since all of it is observable:
//
//   - `each_while` stops when `start > end` (inclusive) or `start >= end`
//     (exclusive), so `5..1` and `5..=1` are both empty rather than descending.
//   - `Discrete.next` answering None means the element type saturated, and std
//     yields `r.start` one last time rather than dropping it. So a range ending
//     at the top of the domain emits its last element.
//   - `step_by` with a step that does not move stops without emitting — so
//     `Range.step_by(1..=9, 0)` is `[]` and not an infinite run of `1`. This is
//     the one place where the stop is not the bound.
//   - `known_count` is `steps_between` plus one for an inclusive end, and it is
//     `None` for an unbounded range — which is what `Iter.count` consults, so an
//     unbounded range must not answer a number here.
//
// std recurses per element in tail position and says so ("Range walks itself by
// recursing per element, so a long drive is only stack-safe because the
// recursive `each_while` call is in tail position"). These are loops. That is
// strictly stronger than the source and observably identical: the corpus drives
// `1..=200_000` through one.
//
// # What is not here
//
// No `RangeEqual` and no `RangeHash`. std declares `impl Display` and
// `impl Debug` for `Range<T>` and declares neither `Equatable` nor `Hashable`,
// so `1..5 == 1..5` and a Range map key are refusals rather than gaps, and
// adding either would be this file inventing a rule std does not have.

// Range is `opaque struct Range<T> where T: Comparable { start: T; end:
// Maybe<T>; inclusive: Bool }`, field for field.
//
// `End` being `Maybe[T]` rather than a `T` plus a bool is the declaration's own
// shape and it carries a fact the pair would not: std documents that when `end`
// is None, "`inclusive` carries no meaning and is canonically `False`". The
// builder produces that canonical form (a literal with no end is never inclusive —
// ast.RangeLit's own rule), so nothing below has to re-establish it, and
// `Inclusive` is simply never read on the unbounded path.
type Range[T any] struct {
	Start     T
	End       Maybe[T]
	Inclusive bool
}

// --- queries, which need no Discrete ----------------------------------------

// RangeContains is `Range.contains` — `n >= start and n <= end` for an
// inclusive range, `n >= start and n < end` for an exclusive one, and `n >=
// start` alone when there is no upper bound.
//
// Written against OrderingRank rather than three separate comparator calls per
// branch so the comparator runs at most twice, which is what std's `and` does by
// short-circuiting.
func RangeContains[T any](fr *Frame, r Range[T], n T, cmp func(fr *Frame, a, b T) Ordering) bool {
	if OrderingRank(cmp(fr, n, r.Start)) < 0 {
		return false
	}
	if r.End.Tag != TagSome {
		return true
	}
	rank := OrderingRank(cmp(fr, n, r.End.Some))
	if r.Inclusive {
		return rank <= 0
	}
	return rank < 0
}

// RangeBounded is `Range.is_bounded` — `case r.end { Some(_) -> True; None ->
// False }`.
//
// The one function here that takes no element method at all. See the header.
func RangeBounded[T any](r Range[T]) bool { return r.End.Tag == TagSome }

// RangeContainsFloat uses Float's interval comparisons. NaN is unordered under
// these operators even though Comparable.compare provides a total sort order.
func RangeContainsFloat(r Range[float64], n float64) bool {
	if !(n >= r.Start) {
		return false
	}
	if r.End.Tag != TagSome {
		return true
	}
	if r.Inclusive {
		return n <= r.End.Some
	}
	return n < r.End.Some
}

// --- iteration --------------------------------------------------------------

// RangeKnownCount is `impl Iter for Range<T>`'s `known_count` override: the
// O(1) element count when the element type can report one.
//
// Three answers and each is std's, in order:
//
//   - `None` for an unbounded range. Not "unknown for now" — an unbounded range
//     has no count, and `Iter.count` consults this before folding, so answering
//     a number here would make `Iter.count(Range.from(1))` return it instead of
//     hanging. Both are wrong; only one is silent.
//   - `Some(0)` when `start > end`, checked before steps_between, because
//     `Discrete.steps_between` is free to answer `Some(0)` for a reversed pair
//     and std does not rely on it.
//   - `steps_between(start, end)` plus one for an inclusive end. So `1..5` is 4
//     and `1..=5` is 5, and `steps_between` may answer `None` — which is a
//     legitimate "I cannot say without walking" from the element type and is
//     passed through rather than converted to a walk.
//
// The count is an Int value of any size: `1..=Int.pow(10, 30)` has 10^30
// elements, and known_count says so. A sequence's own count protocol counts in
// int64 (Seq.Count), and RangeCount64 is this answer there.
func RangeKnownCount[T any](fr *Frame, r Range[T], cmp func(fr *Frame, a, b T) Ordering, steps func(fr *Frame, a, b T) Maybe[Value]) Maybe[Value] {
	if r.End.Tag != TagSome {
		return None[Value]()
	}
	if OrderingRank(cmp(fr, r.Start, r.End.Some)) > 0 {
		return Some[Value](int64(0))
	}
	n := steps(fr, r.Start, r.End.Some)
	if n.Tag != TagSome {
		return None[Value]()
	}
	if r.Inclusive {
		return Some(IntAdd(n.Some, int64(1)))
	}
	return n
}

// RangeCount64 is a range's known count as Seq.Count answers it, in int64. A
// count past int64's range declines, as an element type that cannot say
// does: no run reaches the end of such a range.
func RangeCount64(n Maybe[Value]) Maybe[int64] {
	if n.Tag == TagSome {
		if c, ok := n.Some.(int64); ok {
			return Some(c)
		}
	}
	return None[int64]()
}

// RangeEachWhile is `impl Iter for Range<T> where T: Discrete`'s `each_while`.
//
// std's body recursing in tail position, flattened to a loop. The two exits are
// the ones the header names: the bound (inclusive `start > end`, exclusive
// `start >= end`) answers True having yielded nothing further, and a saturated
// element type — `Discrete.next` answering None — yields `start` one more time
// and answers whatever the consumer said. Dropping that last element is the
// tempting off-by-one and it is observable at the top of any bounded domain.
//
// Note the bound is checked before `next` is called, so a range whose start is
// already past its end never asks the element type for a successor.
func RangeEachWhile[T any](fr *Frame, r Range[T], cmp func(fr *Frame, a, b T) Ordering, next func(fr *Frame, v T) Maybe[T], yield func(fr *Frame, item T) bool) bool {
	cur := r.Start
	for {
		if r.End.Tag == TagSome {
			rank := OrderingRank(cmp(fr, cur, r.End.Some))
			if r.Inclusive {
				if rank > 0 {
					return true
				}
			} else if rank >= 0 {
				return true
			}
		}
		nxt := next(fr, cur)
		if nxt.Tag != TagSome {
			// The element type saturated: `cur` is the last element.
			return yield(fr, cur)
		}
		if !yield(fr, cur) {
			return false
		}
		cur = nxt.Some
	}
}

// RangeSeq views a Range as a push sequence of its elements.
//
// One closure, allocated once, and the walk lives inside `Run` so the sequence
// is replayable, because std/iter.nomi promises that
// binding a pipeline and consuming it twice yields the same sequence, and a
// cursor hoisted into this closure would make the second run empty.
func RangeSeq[T any](r Range[T], cmp func(fr *Frame, a, b T) Ordering, next func(fr *Frame, v T) Maybe[T]) Seq[T] {
	return Seq[T]{Run: func(fr *Frame, yield func(fr *Frame, item T) bool) bool {
		return RangeEachWhile(fr, r, cmp, next, yield)
	}, Endless: rangeEndless(r)}
}

// StepByRangeSeq is `Range.step_by(r, by)`: `impl Iter for StepByRange<T, S>`'s
// `each_while` behind the one-line `Seq` wrapper std's own `step_by` returns.
//
// `StepByRange<T, S>` itself has no Go type here, and that is not an omission.
// std declares it `opaque struct` — file-private, with no `pub` — so no Nomi
// program can name it, hold one, or reach it except as the `Iter<T>` that
// `step_by` answers. A Go type for it would be a representation nothing can
// observe; the `Seq` is the observable value.
//
// The zero-step case is the one that is not about the bound, and it is
// transcribed rather than derived. std tests `next < start or next > start` and
// stops without emitting when neither holds, with its own comment: "A zero step
// would spin forever; stop without emitting, which is what the pull form's
// `None` meant here." So `Range.step_by(1..=9, 0)` is `[]` — not `[1]`, and not
// a hang. A `moved` test written as `!=` would be the same answer here and a
// different one for an element type whose ordering and equality disagree, so the
// comparator is asked exactly as std asks it.
//
// The walk goes the way its first step goes. A step that moves the start
// down walks down to the end, so `Range.step_by(5..=1, -1)` is 5, 4, 3, 2,
// 1 and `5..1` stops before 1; one that moves it up walks up, as a plain
// range does. A range whose end lies the other way is empty:
// `Range.step_by(1..=5, -1)` is `[]`, as a zero step's is. The first step is
// taken once, before the start's bound test, and its answer is the first
// element's next value. A start whose first step saturates walks up, which
// reaches only the start.
//
// The bound test reads `cur` against the end in the walk's direction, so it
// uses `>` / `>=` as RangeEachWhile's `done` does when walking up, and the
// mirror when walking down: std's `in_bounds` with the opposite polarity.
func StepByRangeSeq[T, S any](r Range[T], by S, cmp func(fr *Frame, a, b T) Ordering, step func(fr *Frame, v T, by S) Maybe[T]) Seq[T] {
	return Seq[T]{Run: func(fr *Frame, yield func(fr *Frame, item T) bool) bool {
		cur := r.Start
		nxt := step(fr, cur, by)
		down := nxt.Tag == TagSome && OrderingRank(cmp(fr, nxt.Some, cur)) < 0
		for first := true; ; first = false {
			if r.End.Tag == TagSome {
				rank := OrderingRank(cmp(fr, cur, r.End.Some))
				if down {
					rank = -rank
				}
				if r.Inclusive {
					if rank > 0 {
						return true
					}
				} else if rank >= 0 {
					return true
				}
			}
			if !first {
				nxt = step(fr, cur, by)
			}
			if nxt.Tag != TagSome {
				// The element type saturated: `cur` is the last element.
				return yield(fr, cur)
			}
			if OrderingRank(cmp(fr, nxt.Some, cur)) == 0 {
				// A step that does not move. Stop without emitting.
				return true
			}
			if !yield(fr, cur) {
				return false
			}
			cur = nxt.Some
		}
	}, Endless: stepByEndless(r, by, cmp, step)}
}

// IntRangeSeq is RangeSeq over a `Range<Int>` with std's Int impls run in
// Go: `Comparable.compare` is IntCompare and `Discrete.next` is `Some(n +
// 1)`, which never saturates, so a walk calls no Nomi function and builds
// no Maybe per element. Its Count is std's `known_count` for Int
// (`steps_between`, plus one for an inclusive end).
//
// The walk counts in int64 while the next element fits and moves to IntAdd
// and IntCompare past math.MaxInt64, where an unbounded range or a bound
// past int64 takes it.
func IntRangeSeq(r Range[Value]) Seq[Value] {
	return Seq[Value]{Run: func(fr *Frame, yield func(fr *Frame, item Value) bool) bool {
		return intRangeEachWhile(fr, r, yield)
	}, Count: func(*Frame) Maybe[int64] { return RangeCount64(intRangeKnownCount(r)) }, Endless: rangeEndless(r),
		Pull: func(*Frame) func() (Value, bool) { return intRangeCursor(r) }}
}

// intRangeCursor steps a `Range<Int>` one element per call, as
// intRangeEachWhile walks it: in int64 while the next element fits, then
// through IntAdd and IntCompare.
func intRangeCursor(r Range[Value]) func() (Value, bool) {
	cur, done := r.Start, false
	return func() (Value, bool) {
		if done {
			return nil, false
		}
		if r.End.Tag == TagSome {
			if rank := IntCompare(cur, r.End.Some); rank > 0 || (rank == 0 && !r.Inclusive) {
				done = true
				return nil, false
			}
		}
		v := cur
		if n, small := cur.(int64); small && n < math.MaxInt64 {
			cur = n + 1
		} else {
			cur = IntAdd(cur, int64(1))
		}
		return v, true
	}
}

func intRangeKnownCount(r Range[Value]) Maybe[Value] {
	if r.End.Tag != TagSome {
		return None[Value]()
	}
	if IntCompare(r.Start, r.End.Some) > 0 {
		return Some[Value](int64(0))
	}
	n := IntSub(r.End.Some, r.Start)
	if r.Inclusive {
		n = IntAdd(n, int64(1))
	}
	return Some(n)
}

func intRangeEachWhile(fr *Frame, r Range[Value], yield func(fr *Frame, item Value) bool) bool {
	cur := r.Start
	if start, ok := cur.(int64); ok {
		// stop is the first element not yielded, when it is an int64.
		stop, bounded := int64(math.MaxInt64), false
		if r.End.Tag == TagSome {
			end, ok := r.End.Some.(int64)
			switch {
			case !ok && IntSign(r.End.Some) < 0:
				// An end below int64's range is below every int64 start.
				return true
			case !ok:
			case !r.Inclusive:
				stop, bounded = end, true
			case end < math.MaxInt64:
				stop, bounded = end+1, true
			}
		}
		i := start
		for ; i < stop; i++ {
			if !yield(fr, i) {
				return false
			}
		}
		if bounded {
			return true
		}
		// The walk reached math.MaxInt64, which is not yielded yet.
		cur = i
	}
	for {
		if r.End.Tag == TagSome {
			rank := IntCompare(cur, r.End.Some)
			if rank > 0 || (rank == 0 && !r.Inclusive) {
				return true
			}
		}
		if !yield(fr, cur) {
			return false
		}
		cur = IntAdd(cur, int64(1))
	}
}

// --- rendering --------------------------------------------------------------
