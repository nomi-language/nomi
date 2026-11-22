//go:build nomi_debugprobe

package vmhost

import (
	"os"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/vm"
)

// The Debug probe's target is the universal Debug the front end
// synthesizes, a function whose position is in that Debug's band
// (analysis.UniversalDebugClass), with "std" added for a std module's.
// NOMI_DEBUG_PROBE names the file the probe appends its lines to.
func init() {
	path := os.Getenv("NOMI_DEBUG_PROBE")
	if path == "" {
		return
	}
	out, err := os.OpenFile(path, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o644)
	if err != nil {
		return
	}
	vm.SetDebugProbe(func(f *ir.Func) string {
		if f.Sym() == nil {
			return ""
		}
		if impl, ok := f.Sym().Impl(); !ok || impl.Interface != "Debug" || impl.Func != "inspect" {
			return ""
		}
		pos := f.Pos()
		class := analysis.UniversalDebugClass(pos.Line())
		if class != "" && pos.Stdlib() {
			class = "std-" + class
		}
		return class
	}, out)
}
