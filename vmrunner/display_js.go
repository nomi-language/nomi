//go:build js && wasm

package vmrunner

import (
	"syscall/js"

	"github.com/nomi-language/nomi/internal/stdcanvas"
)

// pageDisplay is the screen a page handed the program, or nil. nomi.js's
// `run`, given a canvas, transfers it to the program's worker and sets
// globalThis.nomiDisplay to { context }, the canvas's 2D context, before
// running the instance. The runner draws on that context
// (stdcanvas.Browser) and puts on the same object the functions the page
// calls with what its reader does: key(code, down), pointer(x, y),
// press() and stop() (stdcanvas.Browser.Events).
func pageDisplay() stdcanvas.Display {
	page := js.Global().Get("nomiDisplay")
	if !page.Truthy() || !page.Get("context").Truthy() {
		return nil
	}
	b := stdcanvas.NewBrowser(page.Get("context"))
	for name, fn := range b.Events() {
		page.Set(name, fn)
	}
	return b
}
