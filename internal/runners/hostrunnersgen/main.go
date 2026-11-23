// Command hostrunnersgen gzips a platform's two runners, the full nomi-vm
// and the lean nomi-vm-nonet, into a directory, and writes beside them a
// `go build -overlay` file that supplies them as the
// internal/runners/nomi-vm.gz and nomi-vm-nonet.gz a build with the
// nomi_hostrunners tag embeds (internal/runners' hostrunners_embed.go). A
// base overlay's replacements, such as the std bundle's
// (internal/irbuild/stdbundlegen), are carried into it, since `go build`
// takes one overlay. Run from the module root:
//
//	go run ./internal/runners/hostrunnersgen "$dir" "$nomi_vm" "$nomi_vm_nonet" ["$base_overlay"]
//	go build -tags nomi_hostrunners -overlay "$dir/overlay.json" ./cmd/nomi
//
// The runners must be the build's own platform's, from the same commit:
// `nomi build` uses them for that platform with no check
// (internal/runners/prebuilt.go). scripts/release.sh builds them just
// before the `nomi` that carries them. The files are never written into
// the source tree, so a build with the tag and no overlay fails to compile.
//
// It prints each runner's size and its gzipped size.
package main

import (
	"bytes"
	"compress/gzip"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
)

func main() {
	if len(os.Args) != 4 && len(os.Args) != 5 {
		fmt.Fprintln(os.Stderr, "usage: hostrunnersgen <dir> <nomi-vm> <nomi-vm-nonet> [<base overlay.json>]")
		os.Exit(2)
	}
	if err := run(os.Args[1], os.Args[2], os.Args[3], os.Args[4:]); err != nil {
		fmt.Fprintf(os.Stderr, "hostrunnersgen: %v\n", err)
		os.Exit(1)
	}
}

func run(dir, full, lean string, base []string) error {
	root, err := os.Getwd()
	if err != nil {
		return err
	}
	pkg := filepath.Join(root, "internal", "runners")
	if _, err := os.Stat(filepath.Join(pkg, "hostrunners_embed.go")); err != nil {
		return fmt.Errorf("run from the module root: %w", err)
	}
	if dir, err = filepath.Abs(dir); err != nil {
		return err
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	overlay := map[string]map[string]string{"Replace": {}}
	if len(base) == 1 {
		data, err := os.ReadFile(base[0])
		if err != nil {
			return err
		}
		if err := json.Unmarshal(data, &overlay); err != nil {
			return fmt.Errorf("%s: %w", base[0], err)
		}
	}
	for _, r := range []struct{ name, src string }{{"nomi-vm.gz", full}, {"nomi-vm-nonet.gz", lean}} {
		name, src := r.name, r.src
		data, err := os.ReadFile(src)
		if err != nil {
			return err
		}
		var buf bytes.Buffer
		zw, err := gzip.NewWriterLevel(&buf, gzip.BestCompression)
		if err != nil {
			return err
		}
		if _, err := zw.Write(data); err != nil {
			return err
		}
		if err := zw.Close(); err != nil {
			return err
		}
		out := filepath.Join(dir, name)
		if err := os.WriteFile(out, buf.Bytes(), 0o644); err != nil {
			return err
		}
		overlay["Replace"][filepath.Join(pkg, name)] = out
		fmt.Printf("%s: %d bytes, %d gzipped\n", filepath.Base(src), len(data), buf.Len())
	}
	data, err := json.Marshal(overlay)
	if err != nil {
		return err
	}
	return os.WriteFile(filepath.Join(dir, "overlay.json"), data, 0o644)
}
