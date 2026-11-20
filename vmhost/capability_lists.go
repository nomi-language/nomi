package vmhost

import (
	"fmt"
	"maps"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/capability"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/modcache"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/suggest"
)

// Capabilities is nomi.toml's capability tables: what a project's own
// code, and the code of the modules it depends on, may reach outside the
// machine (OutsideCallsNotAllowed).
type Capabilities = analysis.Capabilities

// SelfCapabilities is [capabilities.self]: what the project's own files may
// reach.
type SelfCapabilities = analysis.SelfCapabilities

// DepsCapabilities is [capabilities.deps] with [capabilities.deps.modules]:
// what the files of the modules the project depends on may reach.
type DepsCapabilities = analysis.DepsCapabilities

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
// capability tables, and of the std lists each dependency's own
// [capabilities.self] declares, its entries' among them, that names
// nothing a list can allow: a name that is no std module; a key under
// [capabilities.self.modules] that is no module of the project
// (ownModuleProblem); and a module, in [capabilities.deps]' go or
// go_in_tests or under [capabilities.deps.modules], that is not one go.mod
// requires (dependencyProblem). A name that is valid and never reached is
// not a problem. With entries_required under [capabilities.self], each
// module of the project the program holds (ownModules) with no entry is
// one too, at that key, and under [capabilities.deps] each dependency with
// neither an entry nor a [capabilities.self] of its own
// (requiredModules), each with the fix that writes its entry (entryFix).
// A dependency's own table is read only when the project has a
// [capabilities.deps] table.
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
	checkNamesIn := func(path string, data []byte, table, list string, names []string, key ...string) {
		for _, name := range names {
			if problem, hint := capability.UnknownStdName(name); problem != "" {
				at(path, data, analysis.ManifestEntryLine(data, name, key...), fmt.Sprintf("[%s] %s names %s, %s", table, list, name, problem), hint)
			}
		}
	}
	checkNames := func(table, list string, names []string, key ...string) {
		checkNamesIn(path, data, table, list, names, key...)
	}
	// entries checks the entries of list: each key one keyProblem accepts,
	// each name in an accepted entry a std module.
	entries := func(list string, keyProblem func(key string) (problem, hint string)) {
		table := "capabilities." + list
		keys := slices.Sorted(maps.Keys(c.Entries(list)))
		for _, key := range keys {
			if problem, hint := keyProblem(key); problem != "" {
				at(path, data, analysis.ManifestKeyLine(data, analysis.EntryKeyPath(list, key)...),
					fmt.Sprintf("[%s] names %s, %s", table, key, problem), hint)
				continue
			}
			checkNames(table, fmt.Sprintf("%q", key), c.Entries(list)[key], analysis.EntryKeyPath(list, key)...)
		}
	}
	// required is the error of a module entries_required under table finds
	// with no entry under list, with the fix that writes its entry.
	var tightest *Capabilities
	required := func(table, list, module string, hints ...string) {
		at(path, data, analysis.ManifestKeyLine(data, "capabilities", table, "entries_required"),
			fmt.Sprintf("[capabilities.%s] entries_required: %s has no entry", table, module), hints...)
		ds[len(ds)-1].Fix = p.entryFix(list, module, &tightest)
	}
	if s := c.Self; s != nil {
		checkNames("capabilities.self", "std", s.Std, "capabilities", "self", "std")
		checkNames("capabilities.self", "std_in_tests", s.StdInTests, "capabilities", "self", "std_in_tests")
		var modules []string
		entries(analysis.ListSelfModules, func(key string) (string, string) {
			if modules == nil {
				modules = p.projectModules()
			}
			return ownModuleProblem(key, modules)
		})
		if s.EntriesRequired {
			for _, m := range p.ownModules() {
				if _, listed := s.Modules[m]; !listed {
					required("self", analysis.ListSelfModules, m, fmt.Sprintf("add %q under [capabilities.self.modules] in nomi.toml", m))
				}
			}
		}
	}
	d := c.Deps
	if d == nil {
		return ds
	}
	checkNames("capabilities.deps", "std", d.Std, "capabilities", "deps", "std")
	checkNames("capabilities.deps", "std_in_tests", d.StdInTests, "capabilities", "deps", "std_in_tests")
	for _, list := range []struct {
		key     string
		modules []string
	}{{"go", d.Go}, {"go_in_tests", d.GoInTests}} {
		for _, module := range list.modules {
			if problem, hint := p.dependencyProblem(module); problem != "" {
				at(path, data, analysis.ManifestEntryLine(data, module, "capabilities", "deps", list.key),
					fmt.Sprintf("[capabilities.deps] %s names %s, %s", list.key, module, problem), hint)
			}
		}
	}
	entries(analysis.ListDepsModules, p.dependencyProblem)
	for _, m := range p.requiredModules() {
		if m.declares() {
			ownPath := filepath.Join(m.root, "nomi.toml")
			ownData, _ := analysis.ReadManifest(m.root)
			own := m.manifest.Capabilities.Self
			checkNamesIn(ownPath, ownData, "capabilities.self", "std", own.Std, "capabilities", "self", "std")
			for _, key := range slices.Sorted(maps.Keys(own.Modules)) {
				checkNamesIn(ownPath, ownData, "capabilities.self.modules", fmt.Sprintf("%q", key), own.Modules[key], analysis.EntryKeyPath(analysis.ListSelfModules, key)...)
			}
			continue
		}
		if _, listed := d.Modules[m.path]; d.EntriesRequired && !listed {
			required("deps", analysis.ListDepsModules, m.path,
				fmt.Sprintf("add %q under [capabilities.deps.modules] in nomi.toml, or give %s a [capabilities.self] table in its own nomi.toml", m.path, m.path))
		}
	}
	return ds
}

// ownModuleProblem is what is wrong with key, a key under
// [capabilities.self.modules], when it names none of modules, the
// project's (projectModules), with a hint naming the nearest, or else
// every one; both are "" when it names one.
func ownModuleProblem(key string, modules []string) (problem, hint string) {
	if slices.Contains(modules, key) {
		return "", ""
	}
	hint = "a key is a module of this project as its own code imports it: " + strings.Join(modules, ", ")
	if near := suggest.Closest(key, modules); near != "" {
		hint = fmt.Sprintf("did you mean %q?", near)
	}
	return "which is no module of this project", hint
}

// entryFix is the fix of a module entries_required finds with no entry
// under list, one of analysis.EntryLists: the edit to nomi.toml that
// writes module's entry with what its own files reach from the roots `nomi
// check` holds to the lists (tightestLists), as `nomi add` writes a
// dependency's. tightest holds the tightest tables once a fix has walked
// the program, and is walked once. Nil when the program's nomi.toml is
// staged in memory, or the edit cannot be written.
func (p *Program) entryFix(list, module string, tightest **Capabilities) *parser.Fix {
	path, data := p.manifestPath()
	if data == nil || !filepath.IsAbs(path) {
		return nil
	}
	if *tightest == nil {
		var deps []string
		for _, m := range p.requiredModules() {
			deps = append(deps, m.path)
		}
		*tightest = tightestLists(p.walks(p.checkedRoots()), deps, p.ownModules())
	}
	entry := (*tightest).Entries(list)[module]
	to := p.capabilities.Clone()
	to.SetEntry(list, module, entry)
	quoted := make([]string, len(entry))
	for i, n := range entry {
		quoted[i] = fmt.Sprintf("%q", n)
	}
	title := fmt.Sprintf("Write %q = [%s] under [capabilities.%s]", module, strings.Join(quoted, ", "), list)
	fix, err := analysis.CapabilitiesFix(path, data, title, to)
	if err != nil {
		return nil
	}
	return fix
}

// requiredPaths is the path of each module the project's go.mod requires,
// sorted; nil for a program with no project root.
func (p *Program) requiredPaths() []string {
	root := p.prog.Root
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

// unknownModule is what is wrong with module, an entry of WithGo's list of
// the modules that may bind Go, when it is neither the project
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

// dependencyProblem is what is wrong with module, an entry of
// [capabilities.deps]' go or go_in_tests or a key under
// [capabilities.deps.modules], when it is not a module go.mod requires,
// with a hint; both are "" when it is one. The project's own path is not
// one: its own code is [capabilities.self]'s.
func (p *Program) dependencyProblem(module string) (problem, hint string) {
	required := p.requiredPaths()
	switch {
	case slices.Contains(required, module):
		return "", ""
	case module == p.projectModule():
		return "which is this project", "[capabilities.deps] holds the modules it depends on; its own code is held by [capabilities.self]"
	case len(required) == 0:
		return "which go.mod does not require", "go.mod requires no module"
	}
	return "which go.mod does not require", "go.mod requires " + strings.Join(required, ", ")
}

// hostCapabilities is the lists the host holds the program to
// (WithCapabilities, WithGo), as capability tables that hold the whole
// program, or nil when the host gave neither: Self and Deps' ceiling are
// WithCapabilities' names, and the modules WithGo lists may bind Go, the
// project among them when it is listed. With WithGo alone the names are
// none (hostHolds).
func (p *Program) hostCapabilities() *Capabilities {
	if !p.cfg.held && !p.cfg.goHeld {
		return nil
	}
	return &Capabilities{
		Self: &analysis.SelfCapabilities{Std: p.cfg.allowed, Go: slices.Contains(p.cfg.goModules, p.projectModule())},
		Deps: &analysis.DepsCapabilities{Std: append([]string{}, p.cfg.allowed...), Go: p.cfg.goModules},
	}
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
