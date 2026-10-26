//go:build !js

package tourgo

// linkedModules is empty outside the browser: the tree's copy of each tour
// module holds only its browser build (tourgogen.ModuleFiles), so a native
// binary links none of their Go sides, and a block that imports one runs
// only in the tour's wasm (Unlinked).
var linkedModules []linkedModule
