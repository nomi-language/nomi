package vm

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ir"
)

// A call to an iter-sensitive function inside an iteration callback writes
// the callee's answer whole into a temporary of type Any: the value, or the
// *ctlValue its `break` or `continue` left with. ir.CtlRead reads the
// outcome and the value out of it, and ir.ArmStop records that a callee
// answered `break v`, so this activation's own answer stops the iteration.
// See internal/ir/ctl.go.

// ctlReadInstr reads one part of a signalling call's answer.
func ctlReadInstr(fr *frame, n *ir.CtlRead) error {
	v, err := fr.read(n.Src())
	if err != nil {
		return err
	}
	c, signalled := v.(*ctlValue)
	switch n.Part() {
	case ir.CtlPartCode:
		code := int64(ir.CtlNone)
		if signalled {
			code = int64(c.ctl)
		}
		fr.write(n.Dst(), code)
		return nil
	case ir.CtlPartValue:
		if !signalled {
			fr.write(n.Dst(), v)
			return nil
		}
		if c.ctl != ir.CtlEmitStop {
			return fmt.Errorf("vm: %s: a `%s` answer carries no value", fr.fn.Name(), c.ctl)
		}
		fr.write(n.Dst(), c.v)
		return nil
	}
	return fmt.Errorf("vm: %s: %s reads no part", fr.fn.Name(), n)
}

// armedAnswer turns the answer an armed activation is leaving with into the
// stop its callee's `break v` asked for: an ordinary answer v leaves as
// `break v`, a `continue` as a bare `break`, and a `break` as itself.
func (fr *frame) armedAnswer() {
	s := fr.stk
	if c, signalled := s.rr.(*ctlValue); signalled && s.rcls == bankR {
		if c.ctl == ir.CtlSkip {
			s.setRet(&ctlValue{ctl: ir.CtlStop})
		}
		return
	}
	s.setRet(&ctlValue{v: s.ret(), ctl: ir.CtlEmitStop})
}
