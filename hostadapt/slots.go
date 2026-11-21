package hostadapt

import (
	"math"

	"github.com/nomi-language/nomi/rt"
)

// MaxSlots is the most operands a register form takes, and the most parts
// its answer has.
const MaxSlots = 8

// Slots carries one crossing's operands into a register form, and its
// answer back, unboxed, as an engine's registers and a record's slots hold
// them. Operand i is in W[i], S[i] or R[i] by its slot type (rt.SlotType):
// an Int, a Float's bits, a Bool or a Byte in W, an Int past int64's range
// as rt.BigWord in W with its value in Big; a String or a Bytes in S; any
// other value, boxed, in R. The answer's parts go in the same arrays from
// index 0 by their own slot types: one for a value or a payload, one per
// component of a tuple, none for Unit. A None or an Err is its record in
// R[0].
//
// An engine keeps one Slots per goroutine and reuses it, so a register
// form keeps nothing of it past its return.
type Slots struct {
	W   [MaxSlots]uint64
	Big [MaxSlots]*rt.BigInt
	S   [MaxSlots]string
	R   [MaxSlots]rt.Value
}

// RegFunc is a bound adapter's register form: the same call as the
// adapter, over operands and an answer in slots instead of boxed values. It
// answers whether the answer is a Some or an Ok, for a binding that answers
// a Maybe or a Result, and true for any other. It fails as the adapter
// does, with the same errors.
type RegFunc func(fr *rt.Frame, s *Slots) (carried bool, err error)

// Regs is a binding's register form and the slot types of its operands
// and its answer's parts, which an engine reads its registers by.
type Regs struct {
	Fn  RegFunc
	In  []rt.SlotType
	Out []rt.SlotType
	// Carries says the binding answers a Maybe or a Result: Out is the
	// payload's parts, written when the form answers carried.
	Carries bool
}

// Int is operand i as an Int.
func (s *Slots) Int(i int) rt.Int { return rt.IntOfWord(s.W[i], s.Big[i]) }

// IntValue is operand i as an Int Value, boxed.
func (s *Slots) IntValue(i int) rt.Value {
	if s.W[i] == rt.BigWord && s.Big[i] != nil {
		return s.Big[i]
	}
	return int64(s.W[i])
}

// SetInt writes the Int n into part i.
func (s *Slots) SetInt(i int, n rt.Int) { s.W[i], s.Big[i] = n.Word() }

// SetInt64 writes the int64 n into part i.
func (s *Slots) SetInt64(i int, n int64) { s.W[i], s.Big[i] = uint64(n), nil }

// SetUint64 writes the Int u into part i.
func (s *Slots) SetUint64(i int, u uint64) {
	if u <= math.MaxInt64 {
		s.W[i], s.Big[i] = u, nil
		return
	}
	s.SetInt(i, rt.UintInt(u))
}

// SetIntValue writes the Int Value v into part i.
func (s *Slots) SetIntValue(i int, v rt.Value) { s.SetInt(i, rt.IntOf(v)) }

// SlotSigned is operand i, an Int, as Go signed integer type T, refusing a
// value T cannot hold as ToSigned does.
func SlotSigned[T Signed](s *Slots, i int, goType string) (T, error) {
	if s.W[i] == rt.BigWord && s.Big[i] != nil {
		return ToSigned[T](s.Big[i], goType)
	}
	n := int64(s.W[i])
	if t := T(n); int64(t) == n {
		return t, nil
	}
	return ToSigned[T](n, goType)
}

// SlotUnsigned is operand i, an Int, as Go unsigned integer type T, refusing a
// value T cannot hold as ToUnsigned does.
func SlotUnsigned[T Unsigned](s *Slots, i int, goType string) (T, error) {
	if s.W[i] == rt.BigWord && s.Big[i] != nil {
		return ToUnsigned[T](s.Big[i], goType)
	}
	n := int64(s.W[i])
	if t := T(n); n >= 0 && uint64(t) == uint64(n) {
		return t, nil
	}
	return ToUnsigned[T](n, goType)
}

// Value is part i of slot type st, boxed as the rt value of its kind.
func (s *Slots) Value(i int, st rt.SlotType) rt.Value {
	switch st {
	case rt.SlotInt:
		return s.IntValue(i)
	case rt.SlotFloat:
		return rt.WordFloat(s.W[i])
	case rt.SlotBool:
		return rt.WordBool(s.W[i])
	case rt.SlotByte:
		return rt.WordByte(s.W[i])
	case rt.SlotString:
		return s.S[i]
	case rt.SlotBytes:
		return rt.Bytes(s.S[i])
	}
	return s.R[i]
}

// Clear drops the first n parts' references, so the slots keep nothing a
// crossing handed over alive.
func (s *Slots) Clear(n int) {
	// Entry by entry, and only those set: a bulk clear of slices that hold
	// pointers takes the collector's write barrier over every word.
	for i := range n {
		if s.Big[i] != nil {
			s.Big[i] = nil
		}
		if s.S[i] != "" {
			s.S[i] = ""
		}
		if s.R[i] != nil {
			s.R[i] = nil
		}
	}
}
