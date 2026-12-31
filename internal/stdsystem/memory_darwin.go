package stdsystem

import (
	"os"
	"syscall"
	"unsafe"
)

// taskInfo is macOS's struct proc_taskinfo (sys/proc_info.h).
type taskInfo struct {
	virtual, resident uint64
	_                 [4]uint64 // times
	_                 [12]int32 // counts and the priority
}

const (
	callPIDInfo = 2 // PROC_INFO_CALL_PIDINFO
	pidTaskInfo = 4 // PROC_PIDTASKINFO
)

// resident is libproc's proc_pidinfo of this process, made as the system
// call it wraps: neither Go nor golang.org/x/sys has the function.
func resident() int64 {
	var info taskInfo
	n, _, errno := syscall.Syscall6(syscall.SYS_PROC_INFO, callPIDInfo, uintptr(os.Getpid()), pidTaskInfo, 0,
		uintptr(unsafe.Pointer(&info)), unsafe.Sizeof(info))
	if errno != 0 || n != unsafe.Sizeof(info) {
		return 0
	}
	return int64(info.resident)
}
