package ir

import "strconv"

// A call to an iter-sensitive function made inside an iteration callback.
//
// The callee is lowered as a signalling callback is (Return.Ctl), so its
// answer may be a control outcome rather than a value: its `continue`, its
// bare `break`, or its `break v`. The caller's call writes that answer whole
// into a destination of type Any, and the two nodes here read it:
//
//	o    = call keep(acc, x)        Any: the value, or the control outcome
//	code = ctl code o               Int: Ctl, CtlNone for an ordinary value
//	v    = ctl value o              the value, or `break v`'s v
//
// What the caller does with the code is its own graph: a `continue` or bare
// `break` leaves the caller as its own `continue` or bare `break` would, and
// `break v` hands v on as the call's value and arms a stop (ArmStop), since
// `break v` is `return v` then stop: the caller runs on, and the iteration
// stops after the callback answers.

// CtlPart is which part of a signalling call's answer CtlRead reads.
type CtlPart uint8

const (
	// CtlPartCode is the control outcome, an Int: CtlNone for an ordinary
	// answer, else the Ctl the callee's control statement gave.
	CtlPartCode CtlPart = iota + 1
	// CtlPartValue is the answered value: an ordinary answer itself, or the
	// value `break v` carries. A `continue` or bare `break` answers none,
	// and reading one is a machine error.
	CtlPartValue
)

func (p CtlPart) String() string {
	switch p {
	case CtlPartCode:
		return "code"
	case CtlPartValue:
		return "value"
	}
	return "part?"
}

// CtlRead reads one part of a signalling call's answer, src, which the call
// wrote into a temporary of type Any.
type CtlRead struct {
	pos  Pos
	dst  Temp
	src  Temp
	part CtlPart
}

// NewCtlRead reads part of the signalling call answer src into dst.
func NewCtlRead(pos Pos, dst, src Temp, part CtlPart) *CtlRead {
	requirePos(pos, "ir.NewCtlRead")
	if dst == NoTemp || src == NoTemp {
		panic("ir.NewCtlRead needs a destination and an answer")
	}
	if part != CtlPartCode && part != CtlPartValue {
		panic("ir.NewCtlRead: part " + strconv.Itoa(int(part)) + " is no part")
	}
	return &CtlRead{pos: pos, dst: dst, src: src, part: part}
}

func (n *CtlRead) Pos() Pos                     { return n.pos }
func (n *CtlRead) Dst() Temp                    { return n.dst }
func (n *CtlRead) Src() Temp                    { return n.src }
func (n *CtlRead) Part() CtlPart                { return n.part }
func (n *CtlRead) AppendUses(dst []Temp) []Temp { return append(dst, n.src) }
func (n *CtlRead) String() string {
	return n.dst.String() + " = ctl " + n.part.String() + " " + n.src.String()
}
func (n *CtlRead) irNode()  {}
func (n *CtlRead) irInstr() {}

// ArmStop arms the activation's pending stop: a callee it called answered
// `break v`, so once this activation answers, the iteration stops. From
// here its ordinary answer leaves as `break` with that answer (CtlEmitStop),
// and its `continue` as a bare `break`. An activation that tail-calls keeps
// it armed for the callee that replaces it.
type ArmStop struct {
	pos Pos
}

// NewArmStop arms the activation's pending stop.
func NewArmStop(pos Pos) *ArmStop {
	requirePos(pos, "ir.NewArmStop")
	return &ArmStop{pos: pos}
}

func (n *ArmStop) Pos() Pos                     { return n.pos }
func (n *ArmStop) Dst() Temp                    { return NoTemp }
func (n *ArmStop) AppendUses(dst []Temp) []Temp { return dst }
func (n *ArmStop) String() string               { return "armstop" }
func (n *ArmStop) irNode()                      {}
func (n *ArmStop) irInstr()                     {}
