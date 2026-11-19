package vmhost

import (
	"fmt"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/capability"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/modcache"
)

// Capabilities is nomi.toml's [capabilities] table: what a program, and
// each module it requires, may reach outside the machine
// (OutsideCallsNotAllowed).
type Capabilities = analysis.Capabilities

// manifestPath is the program's nomi.toml, where a diagnostic about its
// lists goes, and its text, nil for a manifest staged in memory.
func (p *Program) manifestPath() (string, []byte) {
	if p.cfg.manifest != nil || p.prog.Root == "" {
		return "nomi.toml", nil
	}
	data, _ := analysis.ReadManifest(p.prog.Root)
	return filepath.Join(p.prog.Root, "nomi.toml"), data
}

// capabilityListProblems is a diagnostic for each entry of the program's
// [capabilities] lists, and of the std list each dependency's own
// nomi.toml declares, that names nothing a list can allow: a std module
// with no outside functions, and a module, in `go` or under
// [capabilities.modules], that is neither the project nor one go.mod
// requires (unknownModule). A name that is valid and never reached is not a problem. With
// require_module_lists, each dependency with no std list
// (requiredModules) is one too, at that key; being in `go` is not a std
// list.
func (p *Program) capabilityListProblems() Diagnostics {
	c := p.capabilities
	if c == nil {
		return nil
	}
	path, data := p.manifestPath()
	var ds Diagnostics
	at := func(path string, data []byte, line int, message string, hints ...string) {
		src := string(data)
		if data == nil {
			src = "\n"
		}
		d := frontend.NewDiagnostic(path, src, line, 0, message)
		d.Hints = append(d.Hints, hints...)
		ds = append(ds, d)
	}
	checkNamesIn := func(path string, data []byte, list string, names []string, key ...string) {
		for _, name := range names {
			if problem, hint := capability.UnknownStdName(name); problem != "" {
				at(path, data, analysis.ManifestEntryLine(data, name, key...), fmt.Sprintf("[capabilities] %s names %s, %s", list, name, problem), hint)
			}
		}
	}
	checkNames := func(list string, names []string, key ...string) {
		checkNamesIn(path, data, list, names, key...)
	}
	checkNames("std", c.Std, "capabilities", "std")
	checkNames("std_in_tests", c.StdInTests, "capabilities", "std_in_tests")
	for _, list := range []struct {
		key     string
		modules []string
	}{{"go", c.Go}, {"go_in_tests", c.GoInTests}} {
		for _, module := range list.modules {
			if problem, hint := p.unknownModule(module); problem != "" {
				at(path, data, analysis.ManifestEntryLine(data, module, "capabilities", list.key),
					fmt.Sprintf("[capabilities] %s names %s, %s", list.key, module, problem), hint)
			}
		}
	}
	paths := make([]string, 0, len(c.Modules))
	for module := range c.Modules {
		paths = append(paths, module)
	}
	sort.Strings(paths)
	for _, module := range paths {
		if problem, hint := p.unknownModule(module); problem != "" {
			at(path, data, analysis.ManifestKeyLine(data, "capabilities", "modules", module),
				fmt.Sprintf("[capabilities.modules] names %s, %s", module, problem), hint)
			continue
		}
		checkNames(fmt.Sprintf("modules %q", module), c.Modules[module], "capabilities", "modules", module)
	}
	for _, m := range p.requiredModules() {
		if m.declares() {
			ownPath := filepath.Join(m.root, "nomi.toml")
			ownData, _ := analysis.ReadManifest(m.root)
			checkNamesIn(ownPath, ownData, "std", m.manifest.Capabilities.Std, "capabilities", "std")
			if entry, ok := m.manifest.Capabilities.Modules[m.path]; ok {
				checkNamesIn(ownPath, ownData, fmt.Sprintf("modules %q", m.path), entry, "capabilities", "modules", m.path)
			}
			continue
		}
		if _, listed := c.Modules[m.path]; c.RequireModuleLists && !listed {
			at(path, data, analysis.ManifestKeyLine(data, "capabilities", "require_module_lists"),
				fmt.Sprintf("[capabilities] require_module_lists: %s has no list", m.path),
				fmt.Sprintf("add %q under [capabilities.modules] in nomi.toml, or give %s a [capabilities] table with its own std in its nomi.toml", m.path, m.path))
		}
	}
	return ds
}

// requiredPaths is the path of each module the project's go.mod requires,
// sorted.
func (p *Program) requiredPaths() []string {
	return requiredPathsAt(p.prog.Root)
}

// requiredPathsAt is the path of each module the go.mod in root requires,
// sorted; nil for no root.
func requiredPathsAt(root string) []string {
	if root == "" {
		return nil
	}
	var required []string
	if g, err := modcache.Load(root); err == nil && g != nil {
		for _, d := range g.Deps {
			required = append(required, d.Path)
		}
	}
	sort.Strings(required)
	return required
}

// CapabilityModules is each module path a list of modules in the
// nomi.toml in root may name (unknownModule), sorted: the project's own
// (projectModule) and each module its go.mod requires. The language
// server completes `go` and the keys under [capabilities.modules] from it.
func CapabilityModules(root string) []string {
	out := requiredPathsAt(root)
	project := goModulePath(root)
	if project == "" {
		if m, err := analysis.LoadManifest(root); err == nil {
			project = m.Name
		}
	}
	if project != "" && !slices.Contains(out, project) {
		out = append(out, project)
		sort.Strings(out)
	}
	return out
}

// unknownModule is what is wrong with module, an entry of a list of the
// modules that may bind Go (nomi.toml's `go` and `go_in_tests`, WithGo) or
// a key under [capabilities.modules], when it is neither the project
// (projectModule) nor a module go.mod requires, with a hint naming those;
// both are "" when it is one.
func (p *Program) unknownModule(module string) (problem, hint string) {
	project := p.projectModule()
	required := p.requiredPaths()
	if module == project || slices.Contains(required, module) {
		return "", ""
	}
	hint = "this project is " + project
	if len(required) > 0 {
		hint += ", and go.mod requires " + strings.Join(required, ", ")
	}
	return "which is neither this project nor a module go.mod requires", hint
}

// hostCapabilities is the lists the host holds the program to
// (WithCapabilities, WithGo), as a [capabilities] table with no module
// lists, or nil when the host gave neither. With WithGo alone the table's
// std holds nothing (hostHolds).
func (p *Program) hostCapabilities() *Capabilities {
	if !p.cfg.held && !p.cfg.goHeld {
		return nil
	}
	return &Capabilities{Std: p.cfg.allowed, Go: p.cfg.goModules}
}

// hostHolds reports whether the host's lists hold n, a call over them: a
// Go binding always, and any other call when the host passed
// WithCapabilities, since WithGo alone holds only Go.
func (p *Program) hostHolds(n NotAllowed) bool {
	return n.Binder != "" || p.cfg.held
}

// hostCapabilityProblem is what is wrong with the names the host passed to
// WithCapabilities and WithGo, or nil. WithCapabilities' names are held to
// what an entry of nomi.toml's std lists is held to, with the same words
// (capability.CheckHostList), except that `host:` and a key a table passed
// with WithHosts answers is a name too, which only the host can allow.
// WithGo's are held to what an entry of nomi.toml's `go` is held to.
func (p *Program) hostCapabilityProblem() error {
	if p.cfg.held {
		err := capability.CheckHostList("vmhost.WithCapabilities", "vmhost.WithHosts", "Go is allowed by module, not by package: pass the module that binds it to vmhost.WithGo", p.cfg.allowed,
			func() (map[string]bool, error) { return hostKeys(p.cfg.hosts) })
		if err != nil {
			return err
		}
	}
	seen := map[string]bool{}
	for _, module := range p.cfg.goModules {
		if seen[module] {
			return fmt.Errorf("vmhost.WithGo lists %s twice", module)
		}
		seen[module] = true
		if problem := capability.ModuleProblem(module); problem != "" {
			return fmt.Errorf("vmhost.WithGo: %q %s", module, problem)
		}
		if problem, hint := p.unknownModule(module); problem != "" {
			return fmt.Errorf("vmhost.WithGo names %s, %s (%s)", module, problem, hint)
		}
	}
	return nil
}
