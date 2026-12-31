// Command gen writes rust/nomi-locale/data's root.cldr, locales.cldr and
// collation-cjk.cldr from the CLDR release vendored in rust/nomi-cldr/data.
// It is run by `go generate ./internal/cldrfull`, from that package's
// directory.
package main

import (
	"fmt"
	"os"
	"path/filepath"

	"github.com/nomi-language/nomi/internal/cldrgen"
)

// root is the repository's root from internal/cldrfull.
const root = "../.."

func main() {
	blobs, err := cldrgen.GenerateAll(filepath.Join(root, cldrgen.DataDir))
	if err != nil {
		fmt.Fprintln(os.Stderr, "cldrgen:", err)
		os.Exit(1)
	}
	for name, blob := range blobs {
		if err := os.WriteFile(filepath.Join(root, cldrgen.OutDir, name), blob, 0o644); err != nil {
			fmt.Fprintln(os.Stderr, "cldrgen:", err)
			os.Exit(1)
		}
	}
}
