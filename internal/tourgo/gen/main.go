// Command gen writes internal/tourgo/modules_sources_gen.go
// (tourgogen.SourcesFile). `go generate ./internal/tourgo` runs it in that
// folder.
package main

import (
	"fmt"
	"os"
	"path/filepath"

	"github.com/nomi-language/nomi/internal/tourgo/tourgogen"
)

func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, "tourgo/gen:", err)
		os.Exit(1)
	}
}

func run() error {
	root, err := filepath.Abs(filepath.Join("..", ".."))
	if err != nil {
		return err
	}
	sources, err := tourgogen.SourcesFile(root)
	if err != nil {
		return err
	}
	return os.WriteFile(tourgogen.SourcesFileName, sources, 0o644)
}
