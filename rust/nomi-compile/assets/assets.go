// Package assets embeds the scripts and the page in this directory for the
// Go command, whose own packages an embed directive cannot reach them from.
// Only cmd/nomi imports it.
package assets

import _ "embed"

var (
	// PageJS is the script of a page that `nomi build --web` writes, and
	// Index the page itself, a template.
	//go:embed nomi.js
	PageJS []byte
	//go:embed index.html
	Index string
	// DevJS is what `nomi run --web` adds to that page.
	//go:embed nomi-dev.js
	DevJS []byte
	// WasiJS is nomi-wasi.js, which is written beside a WASI reactor, and
	// WasiDTS its types.
	//go:embed nomi-wasi.js
	WasiJS []byte
	//go:embed nomi-wasi.d.ts
	WasiDTS []byte
)
