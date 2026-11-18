package vmhost

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/capability"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/vm"
)

// CapabilityNotAllowedCode is the Code of the diagnostic for an outside
// call nomi.toml's [capabilities] lists do not allow. Its Args are the
// call's name (`std::fs`), the module over its list (its Go module path,
// or "" for the program's list), and then each name that list allows.
const CapabilityNotAllowedCode = "capability-not-allowed"

// CapabilityNotDeclaredCode is the Code of the diagnostic for an outside
// call in a dependency's files that the dependency's own nomi.toml does
// not allow (NotAllowed.Declared): the module declares less than its code
// reaches, and the fix is in that module. Its Args are
// CapabilityNotAllowedCode's: the call's name, the module, and each name
// the module's own allow holds.
const CapabilityNotDeclaredCode = "capability-not-declared"

// capabilityProblems is the program held to its nomi.toml [capabilities]
// lists, and to the host's list when the host gave one
// (WithCapabilities), from the roots in rs: a diagnostic for each list
// entry that names nothing (capabilityListProblems), or, when every entry
// names something, one for each outside call the roots reach that a list
// does not allow, each call once per list, in position order, with the
// calls. Nil when there are no lists.
func (p *Program) capabilityProblems(rs ...Roots) (Diagnostics, []NotAllowed) {
	host := p.hostCapabilities()
	if p.capabilities == nil && host == nil {
		return nil, nil
	}
	if ds := p.capabilityListProblems(); len(ds) > 0 {
		return ds, nil
	}
	var ds Diagnostics
	var calls []NotAllowed
	seen := map[string]bool{}
	add := func(n NotAllowed, tests bool) {
		key := fmt.Sprint(n.Site, "\x00", n.Name, "\x00", n.Host)
		if seen[key] {
			return
		}
		seen[key] = true
		calls = append(calls, n)
		ds = append(ds, p.notAllowedDiagnostic(n, tests))
	}
	for _, r := range rs {
		outside := p.OutsideCalls(r)
		var declared map[string][]string
		if p.capabilities != nil {
			declared = p.declaredLists(outside)
		}
		for _, n := range notAllowedBy(outside, r.Tests != nil, p.capabilities, declared) {
			add(n, r.Tests != nil)
		}
		for _, n := range notAllowedBy(outside, r.Tests != nil, host, nil) {
			n.Host = true
			add(n, r.Tests != nil)
		}
	}
	return ds, calls
}

// CapabilityError is a program refused because it reaches outside calls
// the lists it is held to do not allow: nomi.toml's [capabilities] lists,
// or the host's (WithCapabilities). Its text is the diagnostics `nomi
// check` prints, one per call, at the call.
type CapabilityError struct {
	// Calls is each call a list does not allow, with whose list it is
	// over and the chain from a root that reaches it.
	Calls []NotAllowed
	// Diagnostics is the error for each of Calls, in the same order.
	Diagnostics Diagnostics
}

func (e *CapabilityError) Error() string { return e.Diagnostics.Error() }

// Unwrap is the diagnostics, which a caller that renders a load's
// errors finds with errors.As.
func (e *CapabilityError) Unwrap() error { return e.Diagnostics }

// capabilityError is capabilityProblems as an error, nil when there are
// none: a *CapabilityError for calls the lists do not allow, and the
// diagnostics alone for list entries that name nothing.
func (p *Program) capabilityError(rs ...Roots) error {
	ds, calls := p.capabilityProblems(rs...)
	switch {
	case len(calls) > 0:
		return &CapabilityError{Calls: calls, Diagnostics: ds}
	case len(ds) > 0:
		return ds
	}
	return nil
}

// holdToHost refuses the program when the host holds it to a list
// (WithCapabilities) and the list has a name that is not one, or the
// program reaches a call the lists do not allow from anything a host can
// run: main and the boot, every function the entry declares, which Call
// may call, and the test cases.
func (p *Program) holdToHost() error {
	if !p.cfg.held {
		return nil
	}
	if err := p.hostCapabilityProblem(); err != nil {
		return err
	}
	rs := []Roots{{Exports: true, Callable: true}}
	if p.prog.HasTests {
		rs = append(rs, Roots{Tests: &TestOptions{}})
	}
	return p.capabilityError(rs...)
}

// checkedRoots is what `nomi check` holds to the lists, as it lowers: main
// and the boot with each exported function, and each test case.
func (p *Program) checkedRoots() []Roots {
	rs := []Roots{{Exports: p.HasExports()}}
	if p.prog.HasTests {
		rs = append(rs, Roots{Tests: &TestOptions{}})
	}
	return rs
}

// notAllowedDiagnostic is the error for n, reached from tests when tests is
// set: at the call, in the program's or a dependency's file, saying who
// reaches what and what the list allows, how the call is reached, and
// which list to add the name to.
func (p *Program) notAllowedDiagnostic(n NotAllowed, tests bool) frontend.Diagnostic {
	path, line, col := n.at.File(), n.at.Line(), n.at.Col()
	if call, ok := nodeAt(p.modulePath(path), line, col).(*ast.Call); ok {
		// A call's own position is its parenthesis; the author reads the
		// call at its callee.
		if l, c := leftmost(call.Func); l > 0 {
			line, col = l, c
		}
	}
	who, them, list := "this program reaches", "", "allow"
	switch {
	case n.Host && tests:
		who = "this program's tests reach"
	case n.Over != "":
		who, them, list = n.Over+" reaches", " it", fmt.Sprintf("%q under [capabilities.modules]", n.Over)
	case tests:
		who, them, list = "this program's tests reach", " them", "allow_in_tests"
	}
	holder := "nomi.toml"
	switch {
	case n.Host:
		holder = "the host"
	case n.Declared:
		holder = "its own nomi.toml"
	}
	d := frontend.NewDiagnostic(path, p.sources[path], line, col, capability.Message(who, n.Name, holder, them, n.Allowed))
	d.Code = CapabilityNotAllowedCode
	d.Args = append([]string{n.Name, n.Over}, n.Allowed...)
	d.Hints = append(d.Hints, vm.ReachText(n.Chain, n.Edge, n.Callee))
	if n.Declared {
		d.Code = CapabilityNotDeclaredCode
		d.Hints = append(d.Hints, p.notDeclaredHints(n)...)
		return d
	}
	if n.ProgramDenies {
		d.Hints = append(d.Hints, fmt.Sprintf("the program's own list, allow under [capabilities], does not allow %s either", n.Name))
	}
	add := fmt.Sprintf("add %q to %s in nomi.toml", n.Name, list)
	switch {
	case n.Host:
		add = capability.HostAddHint(n.Name, "vmhost.WithCapabilities")
	case n.Over == "" && !tests:
		add = fmt.Sprintf("add %q to allow under [capabilities] in nomi.toml", n.Name)
	}
	if n.ProgramDenies {
		add += " and to allow under [capabilities]"
	}
	d.Hints = append(d.Hints, add+", or "+capability.RemoveHint(n.Edge == vm.EdgeBoot))
	return d
}

// notDeclaredHints is the help for n, a call over its module's own list:
// what the project's lists say of it when they do not allow it either, and
// that the module declares less than its code reaches, so the fix is in
// the module's own nomi.toml, named by its path.
func (p *Program) notDeclaredHints(n NotAllowed) []string {
	var hints []string
	if n.EntryDenies || n.ProgramDenies {
		var lists []string
		if n.EntryDenies {
			lists = append(lists, fmt.Sprintf("to %q under [capabilities.modules]", n.Over))
		}
		if n.ProgramDenies {
			lists = append(lists, "to allow under [capabilities]")
		}
		hints = append(hints, fmt.Sprintf("the project's nomi.toml does not allow %s to it either; to allow it there, add %q %s",
			n.Name, n.Name, strings.Join(lists, " and ")))
	}
	toml := "its nomi.toml"
	if m := p.moduleAt(n.at.File()); m != nil {
		toml = p.tomlName(m.root)
	}
	return append(hints, fmt.Sprintf("%s declares less than its code reaches, and the fix is in that module: add %q to allow under [capabilities] in %s, or remove the call",
		n.Over, n.Name, toml))
}
