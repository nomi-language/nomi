package catalogcheck

import (
	"fmt"
	"maps"
	"os"
	"slices"
	"strings"
	"testing"
)

// TestLanguageNamesTable writes the languages' English names for the Rust
// engine's phrase crate (rust/nomi-phrase/src/names.rs) to the file
// NOMI_PHRASE_TABLES names, an absolute path. Without the variable it is
// skipped. Write the file again after langnames.go changes.
func TestLanguageNamesTable(t *testing.T) {
	path := os.Getenv("NOMI_PHRASE_TABLES")
	if path == "" {
		t.Skip("writes the Rust phrase crate's table; set NOMI_PHRASE_TABLES to the file to write")
	}
	var b strings.Builder
	b.WriteString(`//! The languages' English names, written by TestLanguageNamesTable
//! (internal/catalogcheck/langnamesexport_test.go). Do not edit:
//! docs/contributing/harnesses.md ("The Rust engine") says how to write them
//! again.

/// Each language's English name by its tag, in the order of the tags.
pub(crate) const LANGUAGE_NAMES: &[(&str, &str)] = &[
`)
	for _, tag := range slices.Sorted(maps.Keys(languageNames)) {
		fmt.Fprintf(&b, "    (%q, %q),\n", tag, languageNames[tag])
	}
	b.WriteString("];\n")
	if err := os.WriteFile(path, []byte(b.String()), 0o644); err != nil {
		t.Fatal(err)
	}
}
