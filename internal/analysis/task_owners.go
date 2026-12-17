package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// The owners of concurrent work (spec §16 *Supervision*): std::tasks'
// `TaskOwner`, which `Task.spawn` starts a task on, a block's `Scope` or a
// std::supervisors `TaskPool`, and `ActorOwner`, which starts an actor or
// a stream, a `Scope`, a `Supervisor` or what `Actor.as_owner` answers.
var (
	stdTaskOwnerType  = StdType{Module: "std/tasks", Name: "TaskOwner"}
	stdActorOwnerType = StdType{Module: "std/tasks", Name: "ActorOwner"}
	stdSupervisorType = StdType{Module: "std/supervisors", Name: "Supervisor"}
	stdTaskPoolType   = StdType{Module: "std/supervisors", Name: "TaskPool"}
)

// OwnerKindCode tags the error for an owner of the wrong kind: a
// `Supervisor` where a `TaskOwner` is expected, or a `TaskPool` where an
// `ActorOwner` is. Args holds the owner's type and the interface expected.
const OwnerKindCode = "owner-kind"

// ownerKindMismatch is the error at an argument of type argTy, which does
// not implement iface, when the argument is the other kind of owner:
// `Task.spawn(supervisor, ...)` or `Actor.new(pool, ...)`. ok is false for
// any other mismatch.
func ownerKindMismatch(line, col int, label string, argTy Type, iface *InterfaceType) (TypeError, bool) {
	var msg string
	switch t := resolveTypeVar(argTy); {
	case isStdType(iface, stdTaskOwnerType) && isStdType(t, stdSupervisorType):
		msg = "a Supervisor holds actors and streams; start a task on a TaskPool"
	case isStdType(iface, stdActorOwnerType) && isStdType(t, stdTaskPoolType):
		msg = "a TaskPool runs tasks; start an actor or a stream on a Supervisor"
	default:
		return TypeError{}, false
	}
	return TypeError{Line: line, Col: col, Message: fmt.Sprintf("%s: %s", label, msg),
		Code: OwnerKindCode, Args: []string{argTy.String(), iface.Name}}, true
}

// checkTaskOwnerImpl refuses an `impl TaskOwner` outside std: `Task.spawn`
// is answered by the machine for a `Scope` and a `TaskPool` alone.
func (c *checker) checkTaskOwnerImpl(n *ast.ImplBlock, iface *InterfaceType) {
	if isStdType(iface, stdTaskOwnerType) && c.fa != nil && !IsStdlibKey(c.fa.Origin) {
		c.report(implHeaderError(n, "only std can implement `TaskOwner`"))
	}
}
