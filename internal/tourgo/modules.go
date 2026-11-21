package tourgo

import (
	"sort"
	"strings"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/virtualproject"
)

// Module is one Nomi module the tour links for its blocks.
type Module struct {
	// Name is the module's name, its nomi.toml's, which a block imports
	// (`import sqlite`, `import sqlite::describe`).
	Name string
	// Path is its module path, as a [dependencies] entry names it.
	Path string
	// Dir is its directory in this repository, slash-separated.
	Dir string
	// Requires is the names of the tour modules its nomi.toml names, which
	// Source attaches with it (sqlkit's generate tool imports sqlite).
	Requires []string
	// Files is the text of its nomi.toml and Nomi files, its tests left
	// out, by their path in Dir: modules_sources_gen.go's copy of the tree.
	Files map[string]string
	// Embedded is the files its `embed` declarations name, by their path
	// in Dir, each in base64 as its `// FILE: <path> (base64)` section
	// holds it, so a file that is not text reaches the block unchanged.
	Embedded map[string]string
}

// Modules is every module the tour links.
var Modules = []Module{
	// sqlkit's generate tool imports postgres/describe beside
	// sqlite/describe. The driver is Nomi alone over std::net, which has no
	// sockets in the browser, so there every call answers that Postgres
	// cannot be reached.
	{Name: "postgres", Path: "github.com/nomi-language/nomi/lib/sql/postgres", Dir: "lib/sql/postgres", Files: moduleSources["postgres"], Embedded: moduleEmbedded["postgres"]},
	{Name: "sqlite", Path: "github.com/nomi-language/nomi/lib/sql/sqlite", Dir: "lib/sql/sqlite", Files: moduleSources["sqlite"], Embedded: moduleEmbedded["sqlite"]},
	// migrate is sqlkit's migration runner. Its nomi.toml also names the
	// postgres driver, for its tools and tests.
	{Name: "migrate", Path: "github.com/nomi-language/nomi/lib/sql/migrate", Dir: "lib/sql/migrate", Requires: []string{"postgres", "sqlite"}, Files: moduleSources["migrate"], Embedded: moduleEmbedded["migrate"]},
	{Name: "sqlkit", Path: "github.com/nomi-language/nomi/lib/sql/sqlkit", Dir: "lib/sql/sqlkit", Requires: []string{"migrate", "postgres", "sqlite"}, Files: moduleSources["sqlkit"], Embedded: moduleEmbedded["sqlkit"]},
}

// GoWork is the Go workspace file, relative to the repository root, that
// every js/wasm build of the tour (cmd/nomi-wasm) names as GOWORK: the
// compiler's module and the directory of each of Modules.
const GoWork = "internal/tourgo/tour.work"

// ModulesDir is the directory of a block's project that Source writes the
// modules it imports under, one directory each, named by the module.
const ModulesDir = "tour_modules"

// Source is a tour block's source as the tour loads it: src unchanged,
// unless its Nomi files import one of Modules and it names no modules of
// its own (virtualproject's namesModules), which would be the block's to
// state. Then it is src's files (a single-file block's as main.nomi), with
// a [dependencies] table that names each module the block imports and each
// tour module those name, by its path and its directory under ModulesDir,
// in the block's own nomi.toml or in one Source writes, and each module's
// files there, its embedded ones as base64 sections.
func Source(src string) string {
	project, used := importedBy(src)
	if len(used) == 0 {
		return src
	}
	var b strings.Builder
	if strings.Contains(src, "// FILE:") {
		b.WriteString(src)
	} else {
		b.WriteString("// FILE: " + project.EntryName + ".nomi\n" + src)
	}
	if !strings.HasSuffix(src, "\n") {
		b.WriteString("\n")
	}
	deps := "[dependencies]\n"
	for _, m := range used {
		deps += m.Name + " = { module = \"" + m.Path + "\", version = \"v0.0.0\", dir = \"./" + ModulesDir + "/" + m.Name + "\" }\n"
	}
	if project.Manifest != nil {
		// The block's own nomi.toml gains the table.
		text := appendToSection(b.String(), "nomi.toml", "\n"+deps)
		b.Reset()
		b.WriteString(text)
	} else {
		b.WriteString("\n// FILE: nomi.toml\n[module]\nname = \"tour\"\nentry_points = [\"" + project.EntryName + "\"]\n\n" + deps)
	}
	for _, m := range used {
		dir := ModulesDir + "/" + m.Name
		// A tour module's go.mod names the Go module its bindings' Go code
		// is in, as the module's own go.mod does.
		b.WriteString("\n// FILE: " + dir + "/go.mod\nmodule " + m.Path + "\n")
		for _, name := range moduleFiles(m) {
			text := m.Files[name]
			b.WriteString("\n// FILE: " + dir + "/" + name + "\n")
			b.WriteString(text)
			if len(text) > 0 && text[len(text)-1] != '\n' {
				b.WriteString("\n")
			}
		}
		for _, name := range sortedKeys(m.Embedded) {
			b.WriteString("\n// FILE: " + dir + "/" + name + " (base64)\n" + m.Embedded[name])
		}
	}
	return b.String()
}

// appendToSection is src, a marked source, with text added at the end of
// its section named name.
func appendToSection(src, name, text string) string {
	lines := strings.SplitAfter(src, "\n")
	in := false
	for i, line := range lines {
		names := virtualproject.FileNames(strings.TrimRight(line, "\n"))
		ok := len(names) == 1
		switch {
		case ok && in:
			return strings.Join(lines[:i], "") + text + "\n" + strings.Join(lines[i:], "")
		case ok && names[0] == name:
			in = true
		}
	}
	return src + text
}

// Imported is the names of the modules Source attaches to src.
func Imported(src string) []string {
	_, used := importedBy(src)
	names := []string{}
	for _, m := range used {
		names = append(names, m.Name)
	}
	return names
}

// Unlinked is the names of the modules src imports whose Go side this
// binary does not link: every one outside the browser, unless the binary
// is built with the nomi_tourmodules tag in the GoWork workspace. The tour
// recorder and the VM harness leave such a block to the staged wasm, which
// TestTourWasm runs under Node; the doctests run it in a test binary built
// with the tag.
func Unlinked(src string) []string {
	_, used := importedBy(src)
	var out []string
	for _, m := range used {
		linkedHere := false
		for _, lm := range linkedModules {
			if lm.module == m.Path {
				linkedHere = true
			}
		}
		if !linkedHere {
			out = append(out, m.Name)
		}
	}
	return out
}

// importedBy is src's project and the modules Source attaches to it.
func importedBy(src string) (virtualproject.Project, []Module) {
	project, err := virtualproject.FromMarkedSource(src)
	if err != nil || project.Files != nil {
		return project, nil
	}
	sources := []string{project.EntrySource}
	for name, text := range project.VirtualFiles {
		if !strings.HasSuffix(name, ".toml") {
			sources = append(sources, text)
		}
	}
	needed := map[string]bool{}
	var need func(name string)
	need = func(name string) {
		if needed[name] {
			return
		}
		needed[name] = true
		for _, dep := range moduleNamed(name).Requires {
			need(dep)
		}
	}
	for _, m := range Modules {
		for _, text := range sources {
			if imports(text, m.Name) {
				need(m.Name)
				break
			}
		}
	}
	var used []Module
	for _, m := range Modules {
		if needed[m.Name] {
			used = append(used, m)
		}
	}
	return project, used
}

// moduleNamed is the module of Modules named name.
func moduleNamed(name string) Module {
	for _, m := range Modules {
		if m.Name == name {
			return m
		}
	}
	panic("tourgo: no tour module " + name)
}

// moduleFiles is the paths of m's files, in order.
func moduleFiles(m Module) []string { return sortedKeys(m.Files) }

// sortedKeys is files' paths, in order.
func sortedKeys(files map[string]string) []string {
	out := make([]string, 0, len(files))
	for name := range files {
		out = append(out, name)
	}
	sort.Strings(out)
	return out
}

// imports reports whether the Nomi source text imports a file of the
// module named module: an import whose path starts with that segment
// (`sqlite`, `sqlite/describe`, `sqlite.{memory}`). A file that does not
// parse is read as far as it does, so an example being edited keeps its
// modules.
func imports(text, module string) bool {
	if !strings.Contains(text, module) {
		return false
	}
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(text))
	var stmts []*ast.ImportStmt
	for _, n := range nodes {
		switch x := n.(type) {
		case *ast.ImportStmt:
			stmts = append(stmts, x)
		case *ast.ImportBlock:
			stmts = append(stmts, x.Entries...)
		}
	}
	for _, s := range stmts {
		if len(s.ModulePath) == 0 {
			continue
		}
		if id, ok := s.ModulePath[0].(*ast.Ident); ok && id.Name == module {
			return true
		}
	}
	return false
}

// carried is the modules a block's project carries under ModulesDir, as
// Source attached them.
func carried(project virtualproject.Project) []int {
	var out []int
	for i, m := range Modules {
		if _, ok := project.Files[ModulesDir+"/"+m.Name+"/nomi.toml"]; ok {
			out = append(out, i)
		}
	}
	return out
}

// withModules is hosts with the adapters of the modules numbered mods
// beside it.
func withModules(hosts func(*hostadapt.Env) (map[string]hostadapt.Func, error), mods []int) func(*hostadapt.Env) (map[string]hostadapt.Func, error) {
	return func(env *hostadapt.Env) (map[string]hostadapt.Func, error) {
		out := map[string]hostadapt.Func{}
		if hosts != nil {
			own, err := hosts(env)
			if err != nil {
				return nil, err
			}
			for k, f := range own {
				out[k] = f
			}
		}
		for _, i := range mods {
			for _, lm := range linkedModules {
				if lm.module != Modules[i].Path {
					continue
				}
				funcs, err := lm.bind(env)
				if err != nil {
					return nil, err
				}
				for k, f := range funcs {
					out[k] = f
				}
			}
		}
		return out, nil
	}
}

// linkedModule is the adapters of one tour module's bindings, by the
// module's path: bind answers them by the key a program crosses under,
// which a block cannot change, since it does not show the module.
type linkedModule struct {
	module string
	bind   func(*hostadapt.Env) (map[string]hostadapt.Func, error)
}

// ToolHosts is the host table of `nomi tool <module> <name>` run in the
// project of src, a block Source attached its modules to: MarkedHosts',
// with the bindings of the tool's own file, tools/<name>.nomi, also under
// the keys a program whose entry it is crosses under, their bare names
// (`config_text` for `sqlkit/tools/generate.config_text`, a binding keyed
// under its module's name), since the tool runs as that program.
func ToolHosts(src, name string) (func(*hostadapt.Env) (map[string]hostadapt.Func, error), error) {
	hosts, err := MarkedHosts(src)
	if err != nil || hosts == nil {
		return hosts, err
	}
	prefix := "tools/" + name + "."
	return func(env *hostadapt.Env) (map[string]hostadapt.Func, error) {
		funcs, err := hosts(env)
		if err != nil {
			return nil, err
		}
		out := make(map[string]hostadapt.Func, len(funcs))
		for k, f := range funcs {
			out[k] = f
			if _, rest, ok := strings.Cut(k, "/"+prefix); ok {
				out[rest] = f
			} else if bare, ok := strings.CutPrefix(k, prefix); ok {
				out[bare] = f
			}
		}
		return out, nil
	}, nil
}
