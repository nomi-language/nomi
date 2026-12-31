//go:build !darwin && !linux && !windows && !js && !wasip1

package stdsystem

// resident is 0: no call here is known to say.
func resident() int64 { return 0 }
