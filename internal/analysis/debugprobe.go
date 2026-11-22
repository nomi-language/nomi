//go:build nomi_debugprobe

package analysis

// UniversalDebugClass names the universal Debug a synthesized line belongs
// to: "decl" for a module-level type's (SynthesizeUniversalDebug), "block"
// for a type declared in a body (synthesizeBlockDebug), "" for any other
// line. Only the Debug probe reads it (vmhost's debugprobe.go).
func UniversalDebugClass(line int) string {
	if line < synthLineBase {
		return ""
	}
	last := synthLineBase + (synthSlotCount-1)*synthLineStride
	if line >= last {
		return "block"
	}
	slot := (line - synthLineBase) / synthLineStride
	if slot/synthRegionSize != int(synthOriginDecl) {
		return ""
	}
	if slot%synthKindCount != int(synthKindAutoDebug) {
		return ""
	}
	return "decl"
}
