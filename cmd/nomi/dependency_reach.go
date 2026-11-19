package main

// What `nomi add` and `nomi update` say about a dependency they change:
// what its own files reach outside the machine, in the words `nomi
// capabilities` prints under modules (writeModuleReach), and, when
// nomi.toml has a [capabilities] table, whether nomi check passes it. The
// reach is the check's (reachOf, vmhost.Reached), worked out over the
// project before and after the change, so a module is charged for what it
// reaches in this program and nothing else.

import (
	"fmt"
	"io"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/modcache"
	"github.com/nomi-language/nomi/vmhost"
)

// dependencyReach is the project's reach after nomi add or nomi update,
// and before it for an update.
type dependencyReach struct {
	root          string
	before, after *vmhost.Reach
	// failed is why the reach after could not be worked out, or nil.
	failed error
}

// reachAfter works out the project's reach as it is now.
func (d *dependencyReach) reachAfter() {
	d.after, d.failed = reachOf(d.root, nil)
}

// nomiModules is which of paths are Nomi modules (a nomi.toml at their
// root), whose own files can reach anything; a Go module's code is only
// what a binding reaches, charged to the module that binds it.
func nomiModules(root string, paths []string) []string {
	g, err := modcache.Walk(root, cachedModule)
	if err != nil || g == nil {
		return nil
	}
	var out []string
	for _, p := range paths {
		if d, ok := g.Find(p); ok && d.Nomi {
			out = append(out, p)
		}
	}
	return out
}

// write prints what each of modules reaches, under modules, and how the
// update changed it when the reach before is known: a module the program
// does not load is not imported yet. Then, when nomi.toml has a table,
// what the table needs and whether nomi check passes it (writeTableNote).
// A reach that could not be worked out is one line saying why.
func (d *dependencyReach) write(w io.Writer, modules []string, table func(*vmhost.Reach) []string) {
	if len(modules) == 0 {
		return
	}
	if d.failed != nil {
		what := modules[0]
		if len(modules) > 1 {
			what = "the updated modules"
		}
		why, _, _ := strings.Cut(strings.TrimSpace(d.failed.Error()), "\n")
		fmt.Fprintf(w, "could not work out what %s reaches: %s\n", what, why)
		return
	}
	now := reachesByPath(d.after)
	var was map[string]moduleReach
	if d.before != nil {
		was = reachesByPath(d.before)
	}
	fmt.Fprintln(w)
	fmt.Fprintln(w, "modules")
	for _, m := range modules {
		fmt.Fprintln(w, "  "+m)
		u, loaded := now[m]
		if !loaded {
			fmt.Fprintln(w, "    not imported yet")
			continue
		}
		writeModuleReach(w, u)
		if old, ok := was[m]; ok {
			writeReachChange(w, old, u)
		}
	}
	if d.after.Lists == nil {
		return
	}
	fmt.Fprintln(w)
	if table != nil {
		for _, line := range table(d.after) {
			fmt.Fprintln(w, line)
		}
	}
	writeTableNote(w, d.after, d.after.Lists)
}

// reachesByPath is moduleReaches by module path.
func reachesByPath(r *vmhost.Reach) map[string]moduleReach {
	out := map[string]moduleReach{}
	for _, u := range moduleReaches(r) {
		out[u.Path] = u
	}
	return out
}

// writeReachChange prints how a module's reach went from old to u: each
// std name it now also reaches and no longer reaches, and whether it now
// binds Go or no longer does, or that nothing changed.
func writeReachChange(w io.Writer, old, u moduleReach) {
	changed := false
	for _, n := range u.Std {
		if !slices.Contains(old.Std, n) {
			fmt.Fprintf(w, "    now also reaches %s\n", n)
			changed = true
		}
	}
	for _, n := range old.Std {
		if !slices.Contains(u.Std, n) {
			fmt.Fprintf(w, "    no longer reaches %s\n", n)
			changed = true
		}
	}
	switch {
	case u.BindsGo && !old.BindsGo:
		fmt.Fprintln(w, "    now binds Go")
	case old.BindsGo && !u.BindsGo:
		fmt.Fprintln(w, "    no longer binds Go")
	case !changed:
		fmt.Fprintln(w, "    no change")
	}
}

// writeTableNote prints whether lists, nomi.toml's table, allows every
// call r reaches, or how many nomi check refuses. A list entry the check
// refuses on its own, such as a module require_module_lists finds with no
// list, is the check's to report.
func writeTableNote(w io.Writer, r *vmhost.Reach, lists *vmhost.Capabilities) {
	if refused := len(r.NotAllowed(lists)); refused > 0 {
		fmt.Fprintf(w, "nomi check refuses %s under nomi.toml's [capabilities] table; nomi capabilities says how it differs\n", calls(refused))
		return
	}
	fmt.Fprintln(w, "nomi.toml's [capabilities] table allows every call the program reaches")
}

// addToTable is what nomi add writes into nomi.toml's table for module,
// which r reaches, and the lines that say what it did or the user must
// do: with require_module_lists, the module's tightest entry under
// [capabilities.modules] when the program loads it and the table has none;
// and when it binds Go and the table's go (or go_in_tests, when only the
// tests reach its bindings) does not list it, the module in that list when
// allowGo is set, else a line saying it binds Go and what to add. It
// writes nothing when the table needs nothing. r.Lists is the table it
// writes to, and is replaced by the table written.
func addToTable(r *vmhost.Reach, module string, allowGo bool) []string {
	lists := r.Lists
	tight := r.Tightest()
	edited := cloneCapabilities(lists)
	var lines []string
	loaded := slices.Contains(r.Modules, module)
	if _, has := lists.Modules[module]; lists.RequireModuleLists && !has {
		if loaded {
			entry := tight.Modules[module]
			edited.Modules[module] = entry
			quoted := make([]string, len(entry))
			for i, n := range entry {
				quoted[i] = fmt.Sprintf("%q", n)
			}
			lines = append(lines, fmt.Sprintf("wrote %q = [%s] under [capabilities.modules] in nomi.toml", module, strings.Join(quoted, ", ")))
		} else {
			lines = append(lines, "once a file imports it, require_module_lists needs its entry under [capabilities.modules]; nomi capabilities --write writes it")
		}
	}
	goList, goKey := &edited.Go, "go"
	if !slices.Contains(tight.Go, module) {
		goList, goKey = &edited.GoInTests, "go_in_tests"
	}
	bindsGo := slices.Contains(tight.Go, module) || slices.Contains(tight.GoInTests, module)
	if bindsGo && !slices.Contains(*goList, module) && !slices.Contains(lists.Go, module) {
		if allowGo {
			*goList = append(*goList, module)
			lines = append(lines, fmt.Sprintf("added %q to %s under [capabilities] in nomi.toml, so its Go may run", module, goKey))
		} else {
			lines = append(lines, fmt.Sprintf("%s binds Go, which nomi.toml's %s does not allow; add %q to %s under [capabilities] in nomi.toml, or pass --allow-go to nomi add", module, goKey, module, goKey))
		}
	}
	if len(tableChanges(lists, edited)) == 0 {
		return lines
	}
	if err := writeTable(r.Root, edited); err != nil {
		return []string{fmt.Sprintf("could not write nomi.toml's [capabilities] table: %v", err)}
	}
	r.Lists = edited
	return lines
}

// cloneCapabilities is a copy of c that shares no list with it.
func cloneCapabilities(c *vmhost.Capabilities) *vmhost.Capabilities {
	out := *c
	out.Std, out.StdInTests = slices.Clone(c.Std), slices.Clone(c.StdInTests)
	out.Go, out.GoInTests = slices.Clone(c.Go), slices.Clone(c.GoInTests)
	out.Modules = maps.Clone(c.Modules)
	if out.Modules == nil {
		out.Modules = map[string][]string{}
	}
	return &out
}

// writeTable writes c as the [capabilities] table of the nomi.toml in
// root, with the writer --write uses (replaceCapabilityTables).
func writeTable(root string, c *vmhost.Capabilities) error {
	path := filepath.Join(root, "nomi.toml")
	data, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	edited, _, err := replaceCapabilityTables(root, data, c)
	if err != nil {
		return err
	}
	info, err := os.Stat(path)
	if err != nil {
		return err
	}
	return os.WriteFile(path, edited, info.Mode().Perm())
}
