package ffirun

import (
	"fmt"
	"os"
	"path/filepath"

	"golang.org/x/mod/modfile"
)

// writeSyntheticGoMod stamps a wrapper module for a project that has no go.mod
// of its own. It requires the Go modules of the project's Nomi dependencies
// (requireNomiModules) and the compiler's module, which holds the runtime
// library too, and takes its `go` directive from the compiler's, for the
// reasons prepareWrapperModule spells out.
func writeSyntheticGoMod(projectRoot, dst string) error {
	f, err := modfile.Parse(dst, []byte("module nomi-build-wrapper\n"), nil)
	if err != nil {
		return fmt.Errorf("ffirun: starting synthetic go.mod: %w", err)
	}
	if err := requireNomiModules(f, projectRoot); err != nil {
		return err
	}
	if err := prepareWrapperModule(f); err != nil {
		return err
	}
	out, err := f.Format()
	if err != nil {
		return fmt.Errorf("ffirun: formatting synthetic go.mod: %w", err)
	}
	return os.WriteFile(dst, out, 0o644)
}

func findNomiManifestRoot(startDir string) (string, bool) {
	dir := startDir
	for {
		if info, err := os.Stat(filepath.Join(dir, "nomi.toml")); err == nil && !info.IsDir() {
			return dir, true
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return "", false
		}
		dir = parent
	}
}
