// Package data embeds the locale data in this directory for the Go compiler,
// whose own packages an embed directive cannot reach it from. Only
// internal/cldrfull imports it.
package data

import _ "embed"

// Root is what every locale's data needs, Locales each locale's own, and
// CollationCJK the large Chinese and Korean collation tables.
var (
	//go:embed root.cldr
	Root []byte
	//go:embed locales.cldr
	Locales []byte
	//go:embed collation-cjk.cldr
	CollationCJK []byte
)
