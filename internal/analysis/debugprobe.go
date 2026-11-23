//go:build nomi_debugprobe

package analysis

// DebugProbeClass names the synthesized Debug a line belongs to: "decl"
// for a module-level type's name-only Debug (SynthesizeUniversalDebug),
// "block" for a type declared in a body (synthesizeBlockDebug), "" for any
// other line. A `derive Debug` writes no body (derivedDebugBlock). Only the
// Debug probe reads it (vmhost's debugprobe.go).
func DebugProbeClass(line int) string {
	if line < synthLineBase {
		return ""
	}
	last := synthLineBase + (synthSlotCount-1)*synthLineStride
	if line >= last {
		return "block"
	}
	slot := (line - synthLineBase) / synthLineStride
	origin := synthOrigin(slot / synthRegionSize)
	if synthKind((slot-int(origin)*synthRegionSize)%synthKindCount) == synthKindAutoDebug && origin == synthOriginDecl {
		return "decl"
	}
	return ""
}
