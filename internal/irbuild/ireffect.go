package irbuild

import (
	"github.com/nomi-language/nomi/internal/ir"
)

// irEffectObserved is a hook for counting declaration writes. Nothing calls
// it; stdlib.go saves and clears it beside the other observers.
var irEffectObserved func(string, *ir.Symbol)

// irModule owns this compilation unit's retained declarations.
func (g *gen) irModule() *ir.Module {
	if g.irMod == nil {
		g.irMod = ir.NewModule(g.nomiPath)
	}
	return g.irMod
}
