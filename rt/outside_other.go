//go:build !js

package rt

// OutsideBubble runs f. Only a js/wasm build needs f run outside a
// virtual-clock bubble (outside_js.go); everywhere else a call into the
// operating system works the same in a bubble.
func OutsideBubble(f func()) { f() }
