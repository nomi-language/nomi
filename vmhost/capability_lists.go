package vmhost

import (
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ffirun"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/modcache"
	"github.com/nomi-language/nomi/std"
)

// Capabilities is nomi.toml's [capabilities] table: what a program, and
// each module it requires, may reach outside the machine
// (OutsideCallsNotAllowed).
type Capabilities = analysis.Capabilities

// stdNames is StdCapabilityNames, worked out once.
var stdNames struct {
	once  sync.Once
	names []string
}

// StdCapabilityNames is every std name a [capabilities] list may hold,
// sorted: `std::` and each std module a program can import, as the import
// writes it, which is what an outside call into std is named by
// (OutsideCall.Name). A module none of whose functions reaches outside is
// among them: telling those apart needs the whole stdlib lowered, which a
// check does not do, and allowing one allows nothing.
func StdCapabilityNames() []string {
	stdNames.once.Do(func() {
		for _, m := range std.Shared().ModuleNames() {
			if _, internal := analysis.InternalStdModule(m); internal || m == "prelude" {
				continue
			}
			stdNames.names = append(stdNames.names, "std::"+strings.ReplaceAll(m, "/", "::"))
		}
		sort.Strings(stdNames.names)
	})
	return stdNames.names
}

// manifestPath is the program's nomi.toml, where a diagnostic about its
// lists goes, and its text, nil for a manifest staged in memory.
func (p *Program) manifestPath() (string, []byte) {
	if p.cfg.manifest != nil || p.prog.Root == "" {
		return "nomi.toml", nil
	}
	path := filepath.Join(p.prog.Root, "nomi.toml")
	data, _ := os.ReadFile(path)
	return path, data
}

// capabilityListProblems is a diagnostic for each entry of the program's
// [capabilities] lists that names nothing a list can allow: a std module
// with no outside functions, a Go package no `gopkg` declaration in the
// program or its dependencies imports, and a module go.mod does not
// require. A name that is valid and never reached is not a problem.
func (p *Program) capabilityListProblems() Diagnostics {
	c := p.capabilities
	if c == nil {
		return nil
	}
	path, data := p.manifestPath()
	src := string(data)
	if data == nil {
		src = "\n"
	}
	var ds Diagnostics
	at := func(line int, message string, hints ...string) {
		d := frontend.NewDiagnostic(path, src, line, 0, message)
		d.Hints = append(d.Hints, hints...)
		ds = append(ds, d)
	}
	var bound []string
	boundOnce := false
	checkNames := func(list string, names []string, key ...string) {
		for _, name := range names {
			line := analysis.ManifestEntryLine(data, name, key...)
			if module, ok := strings.CutPrefix(name, "std::"); ok {
				valid := StdCapabilityNames()
				if slices.Contains(valid, name) {
					continue
				}
				// The nearest module by its own name, so the shared
				// `std::` does not make a far one look close.
				modules := make([]string, len(valid))
				for i, v := range valid {
					modules[i] = strings.TrimPrefix(v, "std::")
				}
				hint := "name a std module as an import writes it, such as std::fs"
				if near := analysis.ClosestName(module, modules); near != "" {
					hint = fmt.Sprintf("did you mean %q?", "std::"+near)
				}
				at(line, fmt.Sprintf("[capabilities] %s names %s, which is not a std module", list, name), hint)
				continue
			}
			if pkg, ok := strings.CutPrefix(name, "go:"); ok {
				if !boundOnce {
					bound, boundOnce = p.boundGoPackages(), true
				}
				if slices.Contains(bound, pkg) {
					continue
				}
				hint := "the program and its dependencies bind no Go package"
				if len(bound) > 0 {
					names := make([]string, len(bound))
					for i, b := range bound {
						names[i] = "go:" + b
					}
					hint = "the Go packages they bind are " + strings.Join(names, ", ")
				}
				at(line, fmt.Sprintf("[capabilities] %s names %s, which no `gopkg` declaration in the program or its dependencies imports", list, name), hint)
			}
		}
	}
	checkNames("allow", c.Allow, "capabilities", "allow")
	checkNames("allow_in_tests", c.AllowInTests, "capabilities", "allow_in_tests")
	paths := make([]string, 0, len(c.Modules))
	for module := range c.Modules {
		paths = append(paths, module)
	}
	sort.Strings(paths)
	var required []string
	if len(paths) > 0 && p.prog.Root != "" {
		if g, err := modcache.Load(p.prog.Root); err == nil && g != nil {
			for _, d := range g.Deps {
				required = append(required, d.Path)
			}
		}
		sort.Strings(required)
	}
	for _, module := range paths {
		if !slices.Contains(required, module) {
			line := analysis.ManifestKeyLine(data, "capabilities", "modules", module)
			hint := "go.mod requires no module"
			if len(required) > 0 {
				hint = "go.mod requires " + strings.Join(required, ", ")
			}
			at(line, fmt.Sprintf("[capabilities.modules] names %s, which go.mod does not require", module), hint)
			continue
		}
		checkNames(fmt.Sprintf("modules %q", module), c.Modules[module], "capabilities", "modules", module)
	}
	return ds
}

// boundGoPackages is the Go import path of each `gopkg` declaration in the
// program's files and its dependencies', sorted.
func (p *Program) boundGoPackages() []string {
	set := map[string]bool{}
	for _, m := range p.prog.Modules {
		if _, isStd := std.ImageName(m.Path); isStd {
			continue
		}
		for _, path := range ffirun.BoundImportPaths(m.Nodes) {
			set[path] = true
		}
	}
	out := make([]string, 0, len(set))
	for path := range set {
		out = append(out, path)
	}
	sort.Strings(out)
	return out
}
