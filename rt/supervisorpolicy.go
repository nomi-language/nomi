package rt

import "time"

// The policy vocabulary of `std/supervisors`: the four enums a
// `TaskPool.new` or `Supervisor.new` call names. `Restart` is next door in restart.go.
//
// # Why these are here
//
// NormalForm's and RoundingMode's reason, which restart.go states: the VM
// and std's Go adapters both name each type. internal/irbuild/stdenum.go
// anchors them.
//
// # `Backoff`'s shape
//
// `Backoff.Exponential` is a struct-shaped variant of two named fields
// carrying defaults. internal/irbuild has a struct-fields payload form that
// carries per-field Go defaults. The defaults are stated in Go here and in
// Nomi in std/supervisors.nomi, which is two encodings of one fact, held equal
// by TestBackoffDefaultsMatchTheStdDeclaration, exactly as
// TestStdEnumTagsMatchRT holds the tag numbering.

// Backoff is `std/supervisors.Backoff`: when a stopped task runs again and how
// many times, which is a separate question from `Restart`'s whether.
//
// A flat struct rather than a sum with a payload pointer, for Failure's reason:
// only one variant is live at a time, so the fields of the others are dead
// weight of two machine words rather than an indirection on every read.
type Backoff struct {
	// Tag is 1 for Exponential, std/supervisors.nomi's one variant. 0 means
	// never constructed, which the runtime reads as the built-in schedule —
	// see backoffOrDefault.
	Tag uint8
	// MaxRestarts and MaxElapsed are `Exponential`'s two fields.
	//
	// `max_restarts` counts restarts rather than runs, which std states and
	// which the loop in supervisor.go honors: `max_restarts: 3` runs the body
	// at most four times. It is an Int of any size: a budget past int64
	// restarts saturates, and never runs out either.
	MaxRestarts Int
	MaxElapsed  Duration
}

// TagExponential is Backoff's tag for `Exponential`.
const TagExponential uint8 = 1

// The built-in schedule's two bounds: ten restarts or fifteen minutes,
// whichever comes first.
//
// These are the second encoding of `Backoff.Exponential`'s declared field
// defaults — std/supervisors.nomi carries the first, and a caller meets it
// there. Two encodings because rt's own callers and a Go embedder can hand in
// a never-constructed Backoff, which never went through the declaration; held
// equal by TestBackoffDefaultsMatchTheStdDeclaration, which reads the std
// source rather than restating the numbers.
const (
	BackoffDefaultMaxRestarts int64    = 10
	BackoffDefaultMaxElapsed  Duration = Duration(15 * time.Minute)

	// The delay curve, deliberately not configurable: start at a second,
	// double, level off at a minute. std/supervisors.nomi says why — a caller
	// thinks in "how many times" and "for how long".
	backoffFrom = time.Second
	backoffCap  = time.Minute
)

// GiveUp is `std/supervisors.GiveUp`: what happens at the moment the runtime
// decides a task will not run again.
type GiveUp struct {
	// Tag is 1 for Report and 2 for Exit.
	Tag uint8
}

// Tag values for GiveUp, in declaration order.
const (
	TagReport uint8 = 1
	TagExit   uint8 = 2
)

// backoffOrDefault reads a schedule, treating a never-constructed Backoff as
// the built-in one.
//
// The zero value cannot arrive from lowered Nomi — a Backoff is materialized
// only through a construction site, and `TaskPool.new`'s and `Supervisor.new`'s
// declared defaults fill both fields — so this covers rt's own callers and a Go embedder.
func backoffOrDefault(b Backoff) Backoff {
	if b.Tag != 0 {
		return b
	}
	return Backoff{
		Tag:         TagExponential,
		MaxRestarts: SmallInt(BackoffDefaultMaxRestarts),
		MaxElapsed:  BackoffDefaultMaxElapsed,
	}
}

// restartsOnReturn reports whether a task that returned on its own counts as a
// failure. Only `Permanent` says yes; everywhere else returning is how work
// finishes.
func restartsOnReturn(r Restart) bool { return r.Tag == TagPermanent }

// restartsAtAll reports whether any ending puts the task back to work.
func restartsAtAll(r Restart) bool { return r.Tag != TagTemporary && r.Tag != 0 }
