package main

import (
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ffirun"
	"github.com/nomi-language/nomi/internal/gotoolchain"
	"github.com/nomi-language/nomi/internal/modcache"
	"github.com/nomi-language/nomi/internal/modfetch"
)

// offlineFlag is `--offline`, which `run`, `test`, `check`, `build`,
// `fetch` and `add` take: nothing is downloaded, and a module or toolchain
// the caches lack is an error that names it.
const offlineFlag = "--offline"

// takeOffline removes --offline from a command's arguments. For `run` only
// the flags before the program's file are the command's; the rest are the
// program's own.
func takeOffline(cmd string, args []string) ([]string, bool) {
	offline := false
	out := make([]string, 0, len(args))
	for i, arg := range args {
		if cmd == "run" && !isFlag(arg) {
			return append(out, args[i:]...), offline
		}
		if arg == offlineFlag {
			offline = true
			continue
		}
		out = append(out, arg)
	}
	return out, offline
}

// enableDownloads lets this command download what a project needs: the Nomi
// and Go modules its go.mod requires (internal/modfetch, run before the
// front end reads the module cache), and the managed Go toolchain for Go
// bindings. Offline, both refuse and name what is missing, and the go
// command, for a wrapper build, is held to its cache with GOPROXY=off.
func enableDownloads(offline bool, log io.Writer) {
	gotoolchain.AllowDownload(log)
	gotoolchain.SetOffline(offline)
	if offline {
		_ = os.Setenv("GOPROXY", "off")
	}
	// A module download during `run`, `test`, `check` or `build` is named
	// on a terminal only, so a program's captured stderr carries only what
	// it wrote. `nomi add` and `nomi fetch` always name theirs.
	var moduleLog io.Writer
	if isTerminal(os.Stderr) {
		moduleLog = log
	}
	modcache.SetFetcher(func(root string) error {
		_, err := modfetch.Fetch(root, modfetch.Options{Offline: offline, Log: moduleLog})
		return err
	})
}

func isTerminal(f *os.File) bool {
	info, err := f.Stat()
	return err == nil && info.Mode()&os.ModeCharDevice != 0
}

const fetchUsage = "usage: nomi fetch [--offline] [--target <goos>/<goarch>]... [dir]"

// runFetch is `nomi fetch`: everything the project needs, so that a later
// `--offline` command succeeds. It downloads the modules go.mod requires
// (adding to go.mod what a Nomi dependency requires and to go.sum each
// module's checksums), and, for a project with Go bindings, the managed Go
// toolchain when there is no `go`, the compiler module and the Go modules the
// bindings' wrapper builds with, and the runner of each --target.
func runFetch(args []string, offline bool) error {
	dir := "."
	var targets []ffirun.Target
	for i := 0; i < len(args); i++ {
		arg := args[i]
		value, isTarget := strings.CutPrefix(arg, "--target=")
		if arg == "--target" {
			if i+1 >= len(args) {
				return fmt.Errorf("nomi fetch: --target needs <goos>/<goarch>\n%s", fetchUsage)
			}
			i++
			value, isTarget = args[i], true
		}
		if isTarget {
			goos, goarch, ok := strings.Cut(value, "/")
			if !ok || goos == "" || goarch == "" {
				return fmt.Errorf("nomi fetch: --target %q is not <goos>/<goarch>\n%s", value, fetchUsage)
			}
			targets = append(targets, ffirun.ResolveTarget(goos, goarch))
			continue
		}
		if isFlag(arg) {
			return unknownFlag("nomi fetch", arg, fetchUsage)
		}
		if dir != "." {
			return fmt.Errorf("nomi fetch: unexpected argument %q\n%s", arg, fetchUsage)
		}
		dir = arg
	}
	root, err := goModRoot("fetch", dir)
	if err != nil {
		return err
	}
	g, err := modfetch.Fetch(root, modfetch.Options{Offline: offline, Update: true, Log: os.Stderr})
	if err != nil {
		return fmt.Errorf("nomi fetch: %w", err)
	}
	n := 0
	if g != nil {
		for _, d := range g.Deps {
			if !d.Local {
				n++
			}
		}
	}
	if err := ffirun.Fetch(root, targets); err != nil {
		return fmt.Errorf("nomi fetch: %w", err)
	}
	fmt.Printf("%d module%s in the module cache for %s\n", n, plural(n), vmDisplay(root))
	return nil
}

const addUsage = "usage: nomi add [--offline] <module>[@version]"

// runAdd is `nomi add <module>[@version]`: require the module in go.mod
// (its latest release without a version), download it and what the project
// then needs, and record their checksums in go.sum.
func runAdd(args []string, offline bool) error {
	var mods []string
	for _, arg := range args {
		if isFlag(arg) {
			return unknownFlag("nomi add", arg, addUsage)
		}
		mods = append(mods, arg)
	}
	if len(mods) != 1 {
		return errors.New(addUsage)
	}
	root, err := goModRoot("add", ".")
	if err != nil {
		return err
	}
	added, err := modfetch.Add(root, mods[0], modfetch.Options{Offline: offline, Log: os.Stderr})
	if err != nil {
		return fmt.Errorf("nomi add: %w", err)
	}
	what := "a Go module"
	if added.Dir != "" {
		if m, err := analysis.LoadManifest(added.Dir); err == nil {
			what = "module " + m.Name
			if base := filepath.Join(added.Dir, m.Name+".nomi"); isRegular(base) {
				what += "; import " + m.Name
			}
		}
	}
	fmt.Printf("added %s %s (%s)\n", added.Module.Path, added.Module.Version, what)
	return nil
}

// goModRoot is the directory of the go.mod at or above dir, which `nomi
// fetch` and `nomi add` work on.
func goModRoot(cmd, dir string) (string, error) {
	abs, err := filepath.Abs(dir)
	if err != nil {
		return "", err
	}
	if info, err := os.Stat(abs); err != nil {
		return "", fmt.Errorf("nomi %s: %w", cmd, pathError(dir, err))
	} else if !info.IsDir() {
		abs = filepath.Dir(abs)
	}
	for d := abs; ; {
		if isRegular(filepath.Join(d, "go.mod")) {
			return d, nil
		}
		parent := filepath.Dir(d)
		if parent == d {
			break
		}
		d = parent
	}
	return "", fmt.Errorf("nomi %s: no go.mod in %s or above it; a project's dependencies are listed in go.mod "+
		"(create one with a `module <path>` line, such as `module example.com/app`)", cmd, vmDisplay(abs))
}

func isRegular(path string) bool {
	info, err := os.Stat(path)
	return err == nil && info.Mode().IsRegular()
}

func plural(n int) string {
	if n == 1 {
		return ""
	}
	return "s"
}

func vmDisplay(path string) string {
	if wd, err := os.Getwd(); err == nil {
		if rel, err := filepath.Rel(wd, path); err == nil && !strings.HasPrefix(rel, "..") {
			return rel
		}
	}
	return path
}
