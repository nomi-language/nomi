package stdio

import (
	"os"
	"syscall"
)

// ofdSetLock is macOS's F_OFD_SETLK (<sys/fcntl.h>), which package syscall
// does not name.
const ofdSetLock = 90

// syncData is fsync(2), which hands the data and the size to the drive and
// does not ask it to write its own cache to the media: SQLite's ordinary
// sync on macOS. Go's Sync there, which File.sync is, is F_FULLFSYNC, which
// does.
func syncData(f *os.File) error {
	var failed error
	if err := control(f, func(fd uintptr) {
		failed = retryInterrupted(func() error { return syscall.Fsync(int(fd)) })
	}); err != nil {
		return err
	}
	return failed
}
