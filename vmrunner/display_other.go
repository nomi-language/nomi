//go:build !(js && wasm)

package vmrunner

import "github.com/nomi-language/nomi/internal/stdcanvas"

// pageDisplay is display_js.go's screen a page hands the program, which
// only a js/wasm runner has.
func pageDisplay() stdcanvas.Display { return nil }
