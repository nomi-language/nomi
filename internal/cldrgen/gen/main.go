// Command gen writes internal/cldrdata/root.cldr from the CLDR release
// vendored in internal/cldrgen/data. It is run by `go generate
// ./internal/cldrdata`, from that package's directory.
package main

import (
	"fmt"
	"os"

	"github.com/nomi-language/nomi/internal/cldrgen"
)

func main() {
	blob, err := cldrgen.Generate(cldrgen.DataDir)
	if err != nil {
		fmt.Fprintln(os.Stderr, "cldrgen:", err)
		os.Exit(1)
	}
	if err := os.WriteFile(cldrgen.OutputFile, blob, 0o644); err != nil {
		fmt.Fprintln(os.Stderr, "cldrgen:", err)
		os.Exit(1)
	}
}
