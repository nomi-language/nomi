package dap

// Evaluation: watches, hovers, the debug console, and the conditions,
// hit counts and log messages of breakpoints, all evaluated in a stopped
// frame or at a breakpoint (scope). On this process's VM an expression is
// compiled and run through vmhost.Program.CompileExpr and vm.Scope.Run
// (onvm.go). The Rust engine reads variables and their fields, and refuses any
// other expression (onengine.go).
//
// The rules, the same for every client:
//
//   - An expression that can reach an effect (output, files, the clock,
//     tasks), or a call whose cost grows with an argument's value
//     (`String.repeat`), which the step budget cannot stop, is refused
//     before it runs, unless it ends with the marker `// allow effects`, a
//     Nomi comment, so the line stays valid Nomi. A hover never runs one.
//   - An expression reads the app fields in force in the frame, as the
//     code stopped there does; reading one is no effect, and a `with` in
//     the expression lasts for the expression.
//   - Every evaluation runs under a step budget and a deadline, so one that
//     loops forever is stopped and reported.
//   - A variable, or a field path on one (`p.x`, `pair.first`,
//     `nested.second.first`), is read from the frame directly, with nothing
//     compiled. Each step is a name the program could write: a field, or a
//     tuple's ordinal. Anything else (`pair.0`, an index) goes to the
//     compiler, which accepts or rejects it as Nomi does.

import (
	"errors"
	"fmt"
	"strings"

	godap "github.com/google/go-dap"

	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/vmhost"
)

// allowEffectsMarker, ending an expression, lets it reach effects and
// calls whose cost grows with an argument's value.
const allowEffectsMarker = "// allow effects"

// pathOf splits a name, or a path of names from one, at its dots. False for
// any other expression.
func pathOf(expr string) ([]string, bool) {
	parts := strings.Split(strings.TrimSpace(expr), ".")
	for _, p := range parts {
		if !isName(p) {
			return nil, false
		}
	}
	return parts, true
}

func isName(s string) bool {
	if s == "" || !(s[0] == '_' || (s[0] >= 'a' && s[0] <= 'z')) {
		return false
	}
	for i := 0; i < len(s); i++ {
		c := s[i]
		ok := c == '_' || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') ||
			(c == '?' && i == len(s)-1)
		if !ok {
			return false
		}
	}
	return true
}

// evalError words an evaluation's failure for the client.
func evalError(err error) string {
	var effects *vm.EffectsError
	var unbounded *vm.UnboundedError
	var exprErr *vmhost.ExprError
	var failure *vmhost.EvalFailure
	// The synthesized function is `nomi_debug_eval?` when the expression is
	// a Bool.
	expression := strings.NewReplacer("nomi_debug_eval?", "the expression", "nomi_debug_eval", "the expression")
	what := func(calls []string) string {
		var out []string
		for _, e := range calls {
			out = append(out, expression.Replace(e))
		}
		return strings.Join(out, "; ")
	}
	switch {
	case errors.As(err, &effects):
		return "not run, because " + what(effects.Effects) +
			", which is an effect. End the expression with `" + allowEffectsMarker +
			"` to run it anyway; what it does is not undone."
	case errors.As(err, &unbounded):
		return "not run, because " + what(unbounded.Calls) +
			", whose cost grows with its argument, so it may not finish. End the expression with `" + allowEffectsMarker +
			"` to run it anyway."
	case errors.Is(err, vmhost.ErrEvalLimit):
		return fmt.Sprintf("stopped after %d steps or %s without finishing; does the expression loop forever?",
			evalSteps, evalTime)
	case errors.As(err, &exprErr):
		return strings.Join(exprErr.Messages, "\n")
	case errors.As(err, &failure):
		return "the expression failed: " + failure.Text
	}
	return strings.TrimRight(err.Error(), "\n")
}

// splitEffectsMarker is expr without a trailing allow-effects marker, and
// whether it had one.
func splitEffectsMarker(expr string) (string, bool) {
	trimmed := strings.TrimRight(expr, " \t\r\n")
	if rest, found := strings.CutSuffix(trimmed, allowEffectsMarker); found {
		return strings.TrimRight(rest, " \t"), true
	}
	return expr, false
}

func (sess *session) evaluate(r *godap.EvaluateRequest) {
	a := r.Arguments
	if sess.d == nil {
		sess.s.fail(&r.Request, "the program runs without debugging")
		return
	}
	if a.FrameId == 0 {
		sess.s.fail(&r.Request, "the program is running; pause it to evaluate an expression")
		return
	}
	sess.mu.Lock()
	kind, known := sess.frames[a.FrameId]
	sess.mu.Unlock()
	if !known || kind == frameLabel {
		sess.s.fail(&r.Request, "no frame %d to evaluate in; the program resumed", a.FrameId)
		return
	}
	expr, allow := splitEffectsMarker(a.Expression)
	if a.Context == "hover" {
		allow = false
	}
	scope, err := sess.d.Scope(a.FrameId)
	if err != nil {
		sess.s.fail(&r.Request, "%v", err)
		return
	}
	as := asShown
	if a.Context == "clipboard" {
		as = asRow
	}
	v, err := scope.eval(expr, as, allow)
	if err != nil {
		sess.s.fail(&r.Request, "%s", evalError(err))
		return
	}
	typ := v.Type
	if typ == "" {
		typ = v.Value.Type()
	}
	sess.mu.Lock()
	out := sess.variable("", typ, v.Value)
	sess.mu.Unlock()
	body := godap.EvaluateResponseBody{Result: out.Value, Type: typ, VariablesReference: out.VariablesReference,
		NamedVariables: out.NamedVariables, IndexedVariables: out.IndexedVariables}
	if a.Context == "clipboard" {
		body.Result = v.Text
	}
	sess.s.send(&godap.EvaluateResponse{Response: response(&r.Request), Body: body})
}
