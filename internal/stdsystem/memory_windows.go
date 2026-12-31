package stdsystem

import (
	"syscall"
	"unsafe"
)

// The procedure is called through the syscall package rather than
// golang.org/x/sys/windows, which imports net: the lean runner links this
// package and none of net (cmd/nomi-vm's TestLeanVMImportsNoFamilyCode).
var procGetProcessMemoryInfo = syscall.NewLazyDLL("kernel32.dll").NewProc("K32GetProcessMemoryInfo")

// memoryCounters is Windows's PROCESS_MEMORY_COUNTERS.
type memoryCounters struct {
	size, _    uint32
	_          uintptr // the peak of workingSet
	workingSet uintptr
	_          [4]uintptr // quotas
	_          [2]uintptr // the page file's use and its peak
}

// resident is the process's working set.
func resident() int64 {
	process, err := syscall.GetCurrentProcess()
	if err != nil || procGetProcessMemoryInfo.Find() != nil {
		return 0
	}
	var counters memoryCounters
	counters.size = uint32(unsafe.Sizeof(counters))
	ok, _, _ := procGetProcessMemoryInfo.Call(uintptr(process), uintptr(unsafe.Pointer(&counters)), uintptr(counters.size))
	if ok == 0 {
		return 0
	}
	return int64(counters.workingSet)
}
