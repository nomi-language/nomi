// Package stdtable is the stdlib's adapter table: internal/stdlibbindings'
// rows paired with the std facades, as internal/hostgen generates
// internal/stdlibadapters from them. It is its own package so internal/hostgen
// does not import nomi/std, which imports the front end.
package stdtable

import (
	"fmt"
	"reflect"
	"runtime"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/hostgen"
	"github.com/nomi-language/nomi/internal/stdlibbindings"
	"github.com/nomi-language/nomi/std"
)

// Package is the package the stdlib adapters are generated into.
const Package = "stdlibadapters"

// Generate renders internal/stdlibadapters/adapters_gen.go: one adapter
// per row of internal/stdlibbindings' two lists, Funcs and RtFuncs, the table
// that names each Go symbol. The declarations come from the embedded std
// facades. Nothing else is read, so the file is a function of those two inputs
// and the staleness test can regenerate it and compare.
func Generate() ([]byte, error) { return hostgen.Generate(Table()) }

// Table is Generate's input.
func Table() hostgen.Table {
	tb := hostgen.Table{
		Package: Package,
		Header: "// Source: internal/stdlibbindings (the Go symbols) and std/*.nomi (the\n" +
			"// declarations). Regenerate with `go generate ./internal/stdlibadapters`.\n",
		Source:   std.ReadFile,
		ModuleOf: stdRowModule,
	}
	for _, b := range stdlibbindings.Types() {
		tb.Types = append(tb.Types, hostgen.TypeRow{Name: b.Name, Prototype: b.Prototype})
	}
	for _, list := range [][]stdlibbindings.Binding{stdlibbindings.Funcs(), stdlibbindings.RtFuncs()} {
		for _, b := range list {
			tb.Funcs = append(tb.Funcs, hostgen.FuncRow{Name: b.Name, Fn: b.Fn, PanicsPropagate: b.PanicsPropagate})
		}
	}
	return tb
}

// stdRowModule is the std module a stdlib row's `host fn` is declared in. An
// rt function implements a declaration whose key is module-qualified
// (`strings.String.trim`), so the module is the key's first segment; so does
// internal/stdformat, whose functions implement file-level helpers of several
// modules (`int.int_format`, `strings.join_list_raw`). Any other function
// lives in a first-party adapter package, which names its module.
func stdRowModule(row hostgen.FuncRow) (string, error) {
	module, _, found := strings.Cut(row.Name, ".")
	if pkg := goPackageOf(row.Fn); pkg == rtPackage || pkg == formatPackage {
		if !found {
			return "", fmt.Errorf("the key of an rt row is not module-qualified")
		}
		return module, nil
	}
	name, err := stdModuleOf(row.Fn)
	if err != nil {
		return "", err
	}
	// A Go package name runs a module's path together, dropping its `_` and
	// `/`: internal/stdphraseformat implements std/phrase/format.
	if found && strings.NewReplacer("_", "", "/", "").Replace(module) == name {
		return module, nil
	}
	if found && slices.Contains(alsoImplements[name], module) {
		return module, nil
	}
	return name, nil
}

// alsoImplements are the std modules an adapter package implements besides
// its own: internal/stdio is std/io's, and std/fs/host's, the Go-backed half
// of std/fs; internal/stdprocess is std/process/host's, std/process's;
// internal/stdtoml is std/toml/host's, std/toml's; internal/stdcsv and
// internal/stdxml are std/csv/host's and std/xml/host's; internal/stdhttp is
// std/http/host's and std/signatures/host's, whose key encodings need
// crypto/x509, which only the runner with the network links;
// internal/stdpasswords is std/passwords/host's; internal/stdcipher is
// std/cipher/host's and std/key_exchange/host's; internal/stdcompress is
// std/compress/host's; internal/stdsystem is std/system/host's and
// std/tasks' `default_running`;
// internal/stdterminal is std/terminal/host's and std/io's
// `stream_is_terminal?`; internal/stdwasm is std/wasm/host's;
// internal/stdcanvas is std/canvas/host's.
var alsoImplements = map[string][]string{"io": {"fs/host"}, "canvas": {"canvas/host"}, "process": {"process/host"}, "http": {"http/host", "signatures/host"}, "toml": {"toml/host"},
	"csv": {"csv/host"}, "xml": {"xml/host"}, "passwords": {"passwords/host"}, "cipher": {"cipher/host", "key_exchange/host"}, "compress": {"compress/host"},
	"system": {"system/host", "tasks"}, "terminal": {"terminal/host", "io"}, "wasm": {"wasm/host"}}

const (
	rtPackage     = "github.com/nomi-language/nomi/rt"
	formatPackage = "github.com/nomi-language/nomi/internal/stdformat"
)

// goPackageOf is the import path of the package a function value is declared
// in, or "" when it has no symbol.
func goPackageOf(fn any) string {
	f := runtime.FuncForPC(reflect.ValueOf(fn).Pointer())
	if f == nil {
		return ""
	}
	full := f.Name()
	slash := strings.LastIndex(full, "/")
	dot := strings.Index(full[slash+1:], ".")
	if dot < 0 {
		return ""
	}
	return full[:slash+1+dot]
}

// stdModuleOf is the std module a first-party adapter function implements,
// read off its Go package: `internal/std<name>` implements `std/<name>`, with
// the module's underscores dropped from the package name. Every
// first-party adapter package follows that layout, and a binding outside it is
// refused rather than guessed at.
func stdModuleOf(fn any) (string, error) {
	f := runtime.FuncForPC(reflect.ValueOf(fn).Pointer())
	if f == nil {
		return "", fmt.Errorf("the function value has no symbol")
	}
	full := f.Name()
	slash := strings.LastIndex(full, "/")
	dot := strings.Index(full[slash+1:], ".")
	if dot < 0 {
		return "", fmt.Errorf("symbol %q has no package", full)
	}
	pkg := full[:slash+1+dot]
	name, ok := strings.CutPrefix(pkg, "github.com/nomi-language/nomi/internal/std")
	if !ok || name == "" {
		return "", fmt.Errorf("Go package %s is not a first-party adapter package (internal/std<module>)", pkg)
	}
	return name, nil
}
