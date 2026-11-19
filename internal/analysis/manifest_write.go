package analysis

import (
	"errors"
	"fmt"
	"path/filepath"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/parser"
)

// Writing nomi.toml's [capabilities] tables: the package doc, "nomi.toml".

// capabilityListWidth is the width a list is written on one line within.
const capabilityListWidth = 80

// CapabilityChange is one name a list gains or loses from one table to
// another: List is std, std_in_tests, go, go_in_tests or modules, Module
// the entry under [capabilities.modules] for modules, and Name "" for an
// entry with no names.
type CapabilityChange struct {
	Change string `json:"change"`
	List   string `json:"list"`
	Module string `json:"module,omitempty"`
	Name   string `json:"name"`
}

// Label is the list a change is to, as the report prints it.
func (c CapabilityChange) Label() string {
	if c.List == "modules" {
		return fmt.Sprintf("modules %q", c.Module)
	}
	return c.List
}

// CapabilityChanges is what to add to and remove from old, nil for no table,
// to make it to: by list, the names to remove after the names to add.
// RequireModuleLists is not compared.
func CapabilityChanges(old, to *Capabilities) []CapabilityChange {
	if old == nil {
		old = &Capabilities{}
	}
	var adds, removes []CapabilityChange
	diff := func(list, module string, from, into []string) {
		for _, n := range into {
			if !slices.Contains(from, n) {
				adds = append(adds, CapabilityChange{Change: "add", List: list, Module: module, Name: n})
			}
		}
		for _, n := range from {
			if !slices.Contains(into, n) {
				removes = append(removes, CapabilityChange{Change: "remove", List: list, Module: module, Name: n})
			}
		}
	}
	diff("std", "", old.Std, to.Std)
	diff("std_in_tests", "", old.StdInTests, to.StdInTests)
	diff("go", "", old.Go, to.Go)
	diff("go_in_tests", "", old.GoInTests, to.GoInTests)
	var modules []string
	for m := range old.Modules {
		modules = append(modules, m)
	}
	for m := range to.Modules {
		if _, ok := old.Modules[m]; !ok {
			modules = append(modules, m)
		}
	}
	slices.Sort(modules)
	for _, m := range modules {
		from, had := old.Modules[m]
		into, has := to.Modules[m]
		switch {
		case !had && len(into) == 0:
			adds = append(adds, CapabilityChange{Change: "add", List: "modules", Module: m})
		case !has && len(from) == 0:
			removes = append(removes, CapabilityChange{Change: "remove", List: "modules", Module: m})
		default:
			diff("modules", m, from, into)
		}
	}
	return append(adds, removes...)
}

// WriteCapabilityTables is data, the nomi.toml in dir, with its [capabilities]
// and [capabilities.modules] tables written as c (writeCapabilityTable),
// and the text of those two tables as written. Every line outside them is
// kept byte for byte. A table data lacks goes after the other, or at the
// end of the file. A file with CRLF line endings gets them on each line
// of the two tables. The edited text must parse back to c, or nothing is
// written.
func WriteCapabilityTables(dir string, data []byte, c *Capabilities) ([]byte, string, error) {
	was, err := ParseManifestIn(dir, data)
	if err != nil {
		return nil, "", fmt.Errorf("the file does not parse (%v); edit its [capabilities] table by hand", err)
	}
	old := was.Capabilities
	if old == nil {
		old = &Capabilities{}
	}
	text := string(data)
	cr := ""
	if strings.Contains(text, "\r\n") {
		cr = "\r"
	}
	lines := strings.Split(text, "\n")
	capsAt := ManifestTableLayout(data, "capabilities")
	modsAt := ManifestTableLayout(data, "capabilities", "modules")
	caps := writeCapabilityTable(lines, capsAt, "[capabilities]", capabilityKeys(c, old))
	var mods []string
	if len(c.Modules) > 0 || modsAt.Header > 0 {
		mods = writeCapabilityTable(lines, modsAt, "[capabilities.modules]", moduleKeys(c, old))
	}
	both := caps
	if mods != nil {
		both = slices.Concat(caps, []string{""}, mods)
	}
	ended := func(table []string) []string {
		out := make([]string, len(table))
		for i, line := range table {
			out[i] = line + cr
		}
		return out
	}
	replace := func(at ManifestTable, table []string) {
		lines = slices.Concat(lines[:at.Header-1], ended(table), lines[at.Last:])
	}
	switch {
	case capsAt.Header > 0 && modsAt.Header > 0:
		// The later table first, so the earlier one's lines stay put.
		if modsAt.Header > capsAt.Header {
			replace(modsAt, mods)
			replace(capsAt, caps)
		} else {
			replace(capsAt, caps)
			replace(modsAt, mods)
		}
	case capsAt.Header > 0:
		replace(capsAt, both)
	case modsAt.Header > 0:
		replace(modsAt, both)
	default:
		if text != "" && !strings.HasSuffix(text, "\n") {
			text += cr + "\n"
		}
		if text != "" {
			text += cr + "\n"
		}
		lines = strings.Split(text+strings.Join(ended(both), "\n")+cr+"\n", "\n")
	}
	edited := []byte(strings.Join(lines, "\n"))
	m, err := ParseManifestIn(dir, edited)
	if err != nil {
		return nil, "", fmt.Errorf("the edited file does not parse (%v); edit its [capabilities] table by hand", err)
	}
	if m.Capabilities == nil || len(CapabilityChanges(m.Capabilities, c)) > 0 {
		return nil, "", errors.New("the edited file does not hold the table written; edit its [capabilities] table by hand")
	}
	return edited, strings.Join(both, "\n") + "\n", nil
}

// tableKey is a key --write writes in a table: its path as
// ManifestLines.Key holds it, its text when it is written new, the names
// its list holds and held, and the comment a new one ends with.
type tableKey struct {
	path, key  string
	names, was []string
	comment    string
	// kept is a key --write never adds and keeps as the file has it:
	// require_module_lists.
	kept bool
}

// capabilityKeys is what [capabilities] holds as c: std, the other lists
// when they hold a name, and require_module_lists as the file has it.
func capabilityKeys(c, old *Capabilities) []tableKey {
	keys := []tableKey{{path: "std", names: c.Std, was: old.Std}}
	for _, list := range []tableKey{
		{path: "std_in_tests", names: c.StdInTests, was: old.StdInTests},
		{path: "go", names: c.Go, was: old.Go},
		{path: "go_in_tests", names: c.GoInTests, was: old.GoInTests},
	} {
		if len(list.names) > 0 {
			keys = append(keys, list)
		}
	}
	for i := range keys {
		keys[i].key = keys[i].path
	}
	return append(keys, tableKey{path: "require_module_lists", kept: true})
}

// moduleKeys is what [capabilities.modules] holds as c: an entry per
// module by path, one for a module that binds Go saying so.
func moduleKeys(c, old *Capabilities) []tableKey {
	paths := make([]string, 0, len(c.Modules))
	for p := range c.Modules {
		paths = append(paths, p)
	}
	slices.Sort(paths)
	keys := make([]tableKey, len(paths))
	for i, p := range paths {
		keys[i] = tableKey{path: p, key: fmt.Sprintf("%q", p), names: c.Modules[p], was: old.Modules[p]}
		switch {
		case slices.Contains(c.Go, p):
			keys[i].comment = "# binds Go"
		case slices.Contains(c.GoInTests, p):
			keys[i].comment = "# binds Go in tests"
		}
	}
	return keys
}

// writeCapabilityTable is the lines of one table, at in lines, as --write
// writes it with keys: its header as the file has it, then its body in the
// file's order (keptRuns). A key keys holds keeps the comment lines
// directly above it and the comment on its line; its lines are as they
// were when its list holds the same names, and its list is written again
// when not (writeListValue). A key keys does not hold goes, with its
// comments. Then each key the file lacks, in keys' order, with no comment
// but its own; after a blank line when a blank line separates the keys
// the table has.
func writeCapabilityTable(lines []string, at ManifestTable, header string, keys []tableKey) []string {
	out := []string{header}
	if at.Header > 0 {
		out[0] = strings.TrimSuffix(lines[at.Header-1], "\r")
	}
	written := map[string]bool{}
	spaced := false
	out = append(out, keptRuns(lines, at.Body, func(run ManifestLines) ([]string, bool) {
		i := slices.IndexFunc(keys, func(k tableKey) bool { return len(run.Key) == 1 && k.path == run.Key[0] })
		if i < 0 {
			return nil, false
		}
		k := keys[i]
		written[k.path] = true
		if k.kept || sameNames(k.was, k.names) {
			return runLines(lines, run.First, run.Last), true
		}
		return writeListValue(lines, run, k.was, k.names), true
	})...)
	for _, run := range at.Body {
		if run.Key == nil && slices.ContainsFunc(runLines(lines, run.First, run.Last), isBlank) {
			spaced = true
		}
	}
	var added []string
	for _, k := range keys {
		if written[k.path] || k.kept {
			continue
		}
		comment := ""
		if k.comment != "" {
			comment = "  " + k.comment
		}
		added = append(added, tomlList(k.key+" = ", k.names, comment)...)
	}
	if spaced && len(added) > 0 && len(out) > 1 {
		out = append(out, "")
	}
	return append(out, added...)
}

// keptRuns is runs, a table's body or a list's elements, as written: a key
// or an element is write's lines, or nothing when write drops it with its
// comments; a comment no key owns stays where it is; and a run of blank
// lines stays when a line of runs is written after it. Two runs of blank
// lines that dropping a key brings together are the first.
func keptRuns(lines []string, runs []ManifestLines, write func(ManifestLines) ([]string, bool)) []string {
	var out, blank []string
	blankEnds := 0
	text := func(more ...string) {
		out = append(slices.Concat(out, blank), more...)
		blank = nil
	}
	for _, run := range runs {
		if run.Key != nil {
			if more, ok := write(run); ok {
				text(more...)
			}
			continue
		}
		for line := run.First; line <= run.Last; line++ {
			l := strings.TrimSuffix(lines[line-1], "\r")
			switch {
			case !isBlank(l):
				text(l)
			case blank == nil || blankEnds == line-1:
				blank, blankEnds = append(blank, l), line
			}
		}
	}
	return out
}

// writeListValue is a key's lines, run in lines, with its list written as
// names, which held was: the comment lines above it and the text around
// the value stay. A list written one element per line keeps each element
// names holds, with its comments, and gets the others at its end, one per
// line. Any other list is written again whole, the names it keeps in its
// order and then the others, on one line when it fits; a comment inside
// it goes.
func writeListValue(lines []string, run ManifestLines, was, names []string) []string {
	out := runLines(lines, run.First, run.Line-1)
	var added []string
	for _, n := range names {
		if !slices.Contains(was, n) {
			added = append(added, n)
		}
	}
	first := strings.TrimSuffix(lines[run.Line-1], "\r")
	last := strings.TrimSuffix(lines[run.Last-1], "\r")
	if run.Elements != nil {
		indent := "    "
		out = append(out, first)
		out = append(out, keptRuns(lines, run.Elements, func(e ManifestLines) ([]string, bool) {
			if !slices.Contains(names, e.Key[0]) {
				return nil, false
			}
			indent = lines[e.Line-1][:e.ValueStart]
			return runLines(lines, e.First, e.Last), true
		})...)
		for _, n := range added {
			out = append(out, fmt.Sprintf("%s%q,", indent, n))
		}
		return append(out, last)
	}
	var order []string
	for _, n := range was {
		if slices.Contains(names, n) {
			order = append(order, n)
		}
	}
	return append(out, tomlList(first[:run.ValueStart], append(order, added...), last[run.ValueEnd:])...)
}

// runLines is lines first..last (1-based, inclusive), each without a
// carriage return.
func runLines(lines []string, first, last int) []string {
	out := make([]string, 0, max(0, last-first+1))
	for _, l := range lines[first-1 : max(first-1, last)] {
		out = append(out, strings.TrimSuffix(l, "\r"))
	}
	return out
}

func isBlank(line string) bool { return strings.TrimSpace(line) == "" }

// sameNames reports whether a and b hold the same names.
func sameNames(a, b []string) bool {
	if len(a) != len(b) {
		return false
	}
	for _, n := range a {
		if !slices.Contains(b, n) {
			return false
		}
	}
	return true
}

// tomlList is a list of names after prefix (`std = `) and before suffix,
// a comment: on one line when that fits in capabilityListWidth, and with one
// name per line, the suffix on the first, when not.
func tomlList(prefix string, names []string, suffix string) []string {
	quoted := make([]string, len(names))
	for i, n := range names {
		quoted[i] = fmt.Sprintf("%q", n)
	}
	one := prefix + "[" + strings.Join(quoted, ", ") + "]" + suffix
	if len(one) <= capabilityListWidth || len(names) < 2 {
		return []string{one}
	}
	out := []string{prefix + "[" + suffix}
	for _, q := range quoted {
		out = append(out, "    "+q+",")
	}
	return append(out, "]")
}

// Clone is a copy of c that shares no list with it, with a Modules map.
func (c *Capabilities) Clone() *Capabilities {
	out := *c
	out.Std, out.StdInTests = slices.Clone(c.Std), slices.Clone(c.StdInTests)
	out.Go, out.GoInTests = slices.Clone(c.Go), slices.Clone(c.GoInTests)
	out.Modules = make(map[string][]string, len(c.Modules))
	for m, names := range c.Modules {
		out.Modules[m] = slices.Clone(names)
	}
	return &out
}

// CapabilityAdd is one name a fix adds to one list of [capabilities]: List
// is std, std_in_tests, go, go_in_tests or modules, and Module the entry
// under [capabilities.modules] for modules.
type CapabilityAdd struct {
	List, Module, Name string
}

// AllowCapabilities is the fix titled title that adds each of adds to its
// list in data, the nomi.toml at path whose [capabilities] table is c:
// the tables as WriteCapabilityTables writes them with the names added,
// as one edit over the lines that change, applied to path (parser.Fix's
// Path). A name its list already holds adds nothing; nil when nothing is
// added.
func AllowCapabilities(path string, data []byte, c *Capabilities, title string, adds []CapabilityAdd) (*parser.Fix, error) {
	if c == nil {
		return nil, errors.New("the file has no [capabilities] table")
	}
	to := c.Clone()
	added := false
	add := func(list []string, name string) []string {
		if slices.Contains(list, name) {
			return list
		}
		added = true
		return append(list, name)
	}
	for _, a := range adds {
		switch a.List {
		case "std":
			to.Std = add(to.Std, a.Name)
		case "std_in_tests":
			to.StdInTests = add(to.StdInTests, a.Name)
		case "go":
			to.Go = add(to.Go, a.Name)
		case "go_in_tests":
			to.GoInTests = add(to.GoInTests, a.Name)
		case "modules":
			to.Modules[a.Module] = add(to.Modules[a.Module], a.Name)
		default:
			return nil, fmt.Errorf("[capabilities] has no list %q", a.List)
		}
	}
	if !added {
		return nil, nil
	}
	edited, _, err := WriteCapabilityTables(filepath.Dir(path), data, to)
	if err != nil {
		return nil, err
	}
	return &parser.Fix{Title: title, Path: path, Edits: []parser.Edit{lineEdit(data, edited)}}, nil
}

// lineEdit is the one edit that turns old into new, over whole lines: the
// lines from the first that differs to the last that differs, counted
// from each end.
func lineEdit(old, new []byte) parser.Edit {
	a, b := strings.SplitAfter(string(old), "\n"), strings.SplitAfter(string(new), "\n")
	first := 0
	for first < len(a) && first < len(b) && a[first] == b[first] {
		first++
	}
	lastA, lastB := len(a), len(b)
	for lastA > first && lastB > first && a[lastA-1] == b[lastB-1] {
		lastA, lastB = lastA-1, lastB-1
	}
	start := parser.Pos{Line: first + 1, Col: 1}
	end := parser.Pos{Line: lastA + 1, Col: 1}
	if lastA == len(a) && lastA > 0 && !strings.HasSuffix(a[lastA-1], "\n") {
		// The change reaches the old text's last line, which has no line
		// break: the edit ends at that line's end.
		end = parser.Pos{Line: lastA, Col: len(a[lastA-1]) + 1}
	}
	return parser.Edit{Start: start, End: end, Text: strings.Join(b[first:lastB], "")}
}
