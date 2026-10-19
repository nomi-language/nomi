// Command extract writes the trimmed CLDR files internal/cldrgen/data holds
// from an unpacked cldr-json release.
//
//	go run ./internal/cldrgen/extract <dir>
//
// <dir> holds the npm packages cldr-core, cldr-numbers-full and
// cldr-misc-full of the pinned release, each unpacked into a directory of its
// name (cldr-numbers-full/package/main/pl/numbers.json, ...). The files are
// on the npm registry, for example
// https://registry.npmjs.org/cldr-numbers-full/-/cldr-numbers-full-48.2.0.tgz.
//
// It copies cldr-core's numberingSystems.json unchanged, and writes
// numbers.json and listPatterns.json: every locale's numbers.json and
// listPatterns.json gathered into one file each, keeping only the keys
// cldrgen reads (cldrgen.NumberKeys) with their values unchanged. The full
// files are 7.1 MB; the extract keeps the repository addition small. Each
// locale is one line, so a CLDR upgrade's diff reads per locale.
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/cldrgen"
)

func main() {
	if len(os.Args) != 2 {
		fmt.Fprintln(os.Stderr, "usage: go run ./internal/cldrgen/extract <dir of unpacked cldr-json packages>")
		os.Exit(2)
	}
	if err := run(os.Args[1], filepath.Join("internal", "cldrgen", "data")); err != nil {
		fmt.Fprintln(os.Stderr, "extract:", err)
		os.Exit(1)
	}
}

func run(src, out string) error {
	ns, err := os.ReadFile(filepath.Join(src, "cldr-core", "package", "supplemental", "numberingSystems.json"))
	if err != nil {
		return err
	}
	if err := os.WriteFile(filepath.Join(out, "numberingSystems.json"), ns, 0o644); err != nil {
		return err
	}
	numbers, err := gather(filepath.Join(src, "cldr-numbers-full", "package", "main"), "numbers.json", "numbers", trimNumbers)
	if err != nil {
		return err
	}
	if err := write(filepath.Join(out, "numbers.json"), "cldr-numbers-full", "numbers", numbers); err != nil {
		return err
	}
	lists, err := gather(filepath.Join(src, "cldr-misc-full", "package", "main"), "listPatterns.json", "listPatterns",
		func(v map[string]any) map[string]any { return v })
	if err != nil {
		return err
	}
	return write(filepath.Join(out, "listPatterns.json"), "cldr-misc-full", "listPatterns", lists)
}

// gather reads file from every locale directory under dir and answers each
// locale's value under key, trimmed.
func gather(dir, file, key string, trim func(map[string]any) map[string]any) (map[string]map[string]any, error) {
	entries, err := os.ReadDir(dir)
	if err != nil {
		return nil, err
	}
	out := map[string]map[string]any{}
	for _, e := range entries {
		if !e.IsDir() {
			continue
		}
		data, err := os.ReadFile(filepath.Join(dir, e.Name(), file))
		if err != nil {
			return nil, err
		}
		var doc struct {
			Main map[string]map[string]any `json:"main"`
		}
		if err := json.Unmarshal(data, &doc); err != nil {
			return nil, fmt.Errorf("%s/%s: %w", e.Name(), file, err)
		}
		loc, ok := doc.Main[e.Name()]
		if !ok {
			return nil, fmt.Errorf("%s/%s holds no main.%s", e.Name(), file, e.Name())
		}
		v, ok := loc[key].(map[string]any)
		if !ok {
			return nil, fmt.Errorf("%s/%s has no %s", e.Name(), file, key)
		}
		out[e.Name()] = trim(v)
	}
	return out, nil
}

// trimNumbers keeps the keys cldrgen reads from one locale's numbers.
func trimNumbers(v map[string]any) map[string]any {
	out := map[string]any{}
	for k, val := range v {
		switch {
		case k == "defaultNumberingSystem" || k == "minimumGroupingDigits":
			out[k] = val
		case k == "otherNumberingSystems":
			if m, ok := val.(map[string]any); ok && m["native"] != nil {
				out[k] = map[string]any{"native": m["native"]}
			}
		case strings.HasPrefix(k, "symbols-numberSystem-"):
			out[k] = keep(val, cldrgen.SymbolKeys)
		case strings.HasPrefix(k, "decimalFormats-numberSystem-"), strings.HasPrefix(k, "percentFormats-numberSystem-"):
			out[k] = keep(val, []string{"standard"})
		}
	}
	return out
}

func keep(v any, keys []string) map[string]any {
	m, _ := v.(map[string]any)
	out := map[string]any{}
	for _, k := range keys {
		if x, ok := m[k]; ok {
			out[k] = x
		}
	}
	return out
}

// write writes the gathered locales, one per line, sorted.
func write(path, pkg, key string, byLocale map[string]map[string]any) error {
	var b bytes.Buffer
	fmt.Fprintf(&b, "{\n\"_source\": %q,\n\"_cldrVersion\": %q,\n\"main\": {\n",
		fmt.Sprintf("%s %s.0, main/*/%s.json, keys cldrgen does not read removed", pkg, cldrgen.Release, key),
		strings.Split(cldrgen.Release, ".")[0])
	locales := make([]string, 0, len(byLocale))
	for l := range byLocale {
		locales = append(locales, l)
	}
	sort.Strings(locales)
	for i, l := range locales {
		var line bytes.Buffer
		enc := json.NewEncoder(&line) // map keys sorted
		enc.SetEscapeHTML(false)
		if err := enc.Encode(byLocale[l]); err != nil {
			return err
		}
		v := bytes.TrimSuffix(line.Bytes(), []byte("\n"))
		comma := ","
		if i == len(locales)-1 {
			comma = ""
		}
		fmt.Fprintf(&b, "%q: %s%s\n", l, v, comma)
	}
	b.WriteString("}\n}\n")
	return os.WriteFile(path, b.Bytes(), 0o644)
}
