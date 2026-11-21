package vmhost

import (
	"fmt"
	"maps"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/effects"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/modcache"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/suggest"
)

// Effects is nomi.toml's effects tables: the effects a
// project's own code, and the code of the modules it depends on, may have
// (EffectCallsNotAllowed).
type Effects = analysis.Effects

// SelfEffects is [effects.self]: the effects the project's own
// files may have.
type SelfEffects = analysis.SelfEffects

// DepsEffects is [effects.deps] with [effects.deps.modules]:
// the effects the files of the modules the project depends on may have.
type DepsEffects = analysis.DepsEffects

// manifestPath is the program's nomi.toml, where a diagnostic about its
// lists goes, and its text, nil for a manifest staged in memory.
func (p *Program) manifestPath() (string, []byte) {
	if p.cfg.manifest != nil || p.prog.Root == "" {
		return "nomi.toml", nil
	}
	data, _ := analysis.ReadManifest(p.prog.Root)
	return filepath.Join(p.prog.Root, "nomi.toml"), data
}

// effectListProblems is a diagnostic for each entry of the program's
// effects tables, and of the std lists each dependency's own
// [effects.self] declares, its entries' among them, that names
// nothing a list can allow: a name that is no std module; a key under
// [effects.self.modules] that is no module of the project
// (ownModuleProblem); and a module, in [effects.deps]' go or
// go_in_tests or under [effects.deps.modules], that is not one go.mod
// requires (dependencyProblem). A name that is valid and never reached is
// not a problem. With entries_required under [effects.self], each
// module of the project the program holds (ownModules) with no entry is
// one too, at that key, and under [effects.deps] each dependency with
// neither an entry nor an [effects.self] of its own
// (requiredModules), each with the fix that writes its entry (entryFix).
// A dependency's own table is read only when the project has an
// [effects.deps] table.
func (p *Program) effectListProblems() Diagnostics {
	c := p.effects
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
			if problem, hint := effects.UnknownStdName(name); problem != "" {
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
		table := "effects." + list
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
	var tightest *Effects
	required := func(table, list, module string, hints ...string) {
		at(path, data, analysis.ManifestKeyLine(data, "effects", table, "entries_required"),
			fmt.Sprintf("[effects.%s] entries_required: %s has no entry", table, module), hints...)
		ds[len(ds)-1].Fix = p.entryFix(list, module, &tightest)
	}
	if s := c.Self; s != nil {
		checkNames("effects.self", "std", s.Std, "effects", "self", "std")
		checkNames("effects.self", "std_in_tests", s.StdInTests, "effects", "self", "std_in_tests")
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
					required("self", analysis.ListSelfModules, m, fmt.Sprintf("add %q under [effects.self.modules] in nomi.toml", m))
				}
			}
		}
	}
	d := c.Deps
	if d == nil {
		return ds
	}
	checkNames("effects.deps", "std", d.Std, "effects", "deps", "std")
	checkNames("effects.deps", "std_in_tests", d.StdInTests, "effects", "deps", "std_in_tests")
	for _, list := range []struct {
		key     string
		modules []string
	}{{"go", d.Go}, {"go_in_tests", d.GoInTests}} {
		for _, module := range list.modules {
			if problem, hint := p.dependencyProblem(module); problem != "" {
				at(path, data, analysis.ManifestEntryLine(data, module, "effects", "deps", list.key),
					fmt.Sprintf("[effects.deps] %s names %s, %s", list.key, module, problem), hint)
			}
		}
	}
	entries(analysis.ListDepsModules, p.dependencyProblem)
	for _, m := range p.requiredModules() {
		if m.declares() {
			ownPath := filepath.Join(m.root, "nomi.toml")
			ownData, _ := analysis.ReadManifest(m.root)
			own := m.manifest.Effects.Self
			checkNamesIn(ownPath, ownData, "effects.self", "std", own.Std, "effects", "self", "std")
			for _, key := range slices.Sorted(maps.Keys(own.Modules)) {
				checkNamesIn(ownPath, ownData, "effects.self.modules", fmt.Sprintf("%q", key), own.Modules[key], analysis.EntryKeyPath(analysis.ListSelfModules, key)...)
			}
			continue
		}
		if _, listed := d.Modules[m.path]; d.EntriesRequired && !listed {
			required("deps", analysis.ListDepsModules, m.path,
				fmt.Sprintf("add %q under [effects.deps.modules] in nomi.toml, or give %s an [effects.self] table in its own nomi.toml", m.path, m.path))
		}
	}
	return ds
}

// ownModuleProblem is what is wrong with key, a key under
// [effects.self.modules], when it names none of modules, the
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
func (p *Program) entryFix(list, module string, tightest **Effects) *parser.Fix {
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
	to := p.effects.Clone()
	to.SetEntry(list, module, entry)
	quoted := make([]string, len(entry))
	for i, n := range entry {
		quoted[i] = fmt.Sprintf("%q", n)
	}
	title := fmt.Sprintf("Write %q = [%s] under [effects.%s]", module, strings.Join(quoted, ", "), list)
	fix, err := analysis.EffectsFix(path, data, title, to)
	if err != nil {
		return nil
	}
	return fix
}

// requiredPaths is the name of each module the project needs
// (modcache.Dep.Name), sorted; nil for a program with no project root.
func (p *Program) requiredPaths() []string {
	root := p.prog.Root
	if root == "" {
		return nil
	}
	var required []string
	if g, err := modcache.Load(root); err == nil && g != nil {
		for _, d := range g.Deps {
			required = append(required, d.Name)
		}
	}
	sort.Strings(required)
	return required
}

// unknownModule is what is wrong with module, an entry of WithGo's list of
// the modules that may bind Go, when it is neither the project
// (projectModule) nor a module the project needs, with a hint naming
// those; both are "" when it is one.
func (p *Program) unknownModule(module string) (problem, hint string) {
	project := p.projectModule()
	required := p.requiredPaths()
	if module == project || slices.Contains(required, module) {
		return "", ""
	}
	hint = "this project is " + project
	if len(required) > 0 {
		hint += ", and its dependencies are " + strings.Join(required, ", ")
	}
	return "which is neither this project nor one of its dependencies", hint
}

// dependencyProblem is what is wrong with module, an entry of
// [effects.deps]' go or go_in_tests or a key under
// [effects.deps.modules], when it is not the name of a module the project
// needs, with a hint; both are "" when it is one. The project's own name
// is not one: its own code is [effects.self]'s.
func (p *Program) dependencyProblem(module string) (problem, hint string) {
	required := p.requiredPaths()
	switch {
	case slices.Contains(required, module):
		return "", ""
	case module == p.projectModule() || module == p.ownName():
		return "which is this project", "[effects.deps] holds the modules it depends on; its own code is held by [effects.self]"
	case len(required) == 0:
		return "which is not a dependency of this project", "the project has no dependencies"
	}
	// A dependency is named by its name in the program, the key the
	// project's [dependencies] gives it, never by its module path or its
	// own [module].name.
	if g, err := modcache.Load(p.prog.Root); err == nil && g != nil {
		for _, d := range g.Deps {
			if d.Name != module && (d.Path == module || d.Self == module) {
				return "which is not a dependency's name in this project", fmt.Sprintf("did you mean %q? a dependency is named by its key under [dependencies]", d.Name)
			}
		}
	}
	if near := suggest.Closest(module, required); near != "" {
		return "which is not a dependency of this project", fmt.Sprintf("did you mean %q?", near)
	}
	return "which is not a dependency of this project", "its dependencies are " + strings.Join(required, ", ")
}

// ownName is the project's [module].name, or "".
func (p *Program) ownName() string {
	if m := programManifest(p.prog.Root, p.cfg.manifest); m != nil {
		return m.Name
	}
	return ""
}

// hostEffects is the lists the host holds the program to
// (WithEffects, WithGo), as effects tables that hold the whole
// program, or nil when the host gave neither: Self and Deps' ceiling are
// WithEffects' names, and the modules WithGo lists may bind Go, the
// project among them when it is listed. With WithGo alone the names are
// none (hostHolds).
func (p *Program) hostEffects() *Effects {
	if !p.cfg.held && !p.cfg.goHeld {
		return nil
	}
	return &Effects{
		Self: &analysis.SelfEffects{Std: p.cfg.allowed, Go: slices.Contains(p.cfg.goModules, p.projectModule())},
		Deps: &analysis.DepsEffects{Std: append([]string{}, p.cfg.allowed...), Go: p.cfg.goModules},
	}
}

// hostHolds reports whether the host's lists hold n, a call over them: a
// Go binding always, and any other call when the host passed
// WithEffects, since WithGo alone holds only Go.
func (p *Program) hostHolds(n NotAllowed) bool {
	return n.Binder != "" || p.cfg.held
}

// hostEffectProblem is what is wrong with the names the host passed to
// WithEffects and WithGo, or nil. WithEffects' names are held to
// what an entry of nomi.toml's std lists is held to, with the same words
// (effects.CheckHostList), except that `host:` and a key a table passed
// with WithHosts answers is a name too, which only the host can allow.
// WithGo's are held to what an entry of nomi.toml's `go` is held to.
func (p *Program) hostEffectProblem() error {
	if p.cfg.held {
		err := effects.CheckHostList("vmhost.WithEffects", "vmhost.WithHosts", "Go is allowed by module, not by package: pass the module that binds it to vmhost.WithGo", p.cfg.allowed,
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
		if problem := effects.ModuleProblem(module); problem != "" {
			return fmt.Errorf("vmhost.WithGo: %q %s", module, problem)
		}
		if problem, hint := p.unknownModule(module); problem != "" {
			return fmt.Errorf("vmhost.WithGo names %s, %s (%s)", module, problem, hint)
		}
	}
	return nil
}
