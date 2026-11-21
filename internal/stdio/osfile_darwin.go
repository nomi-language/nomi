package stdio

import "os"

// ofdSetLock is macOS's F_OFD_SETLK (<sys/fcntl.h>), which package syscall
// does not name.
const ofdSetLock = 90

// syncData is a whole sync. Go's Sync on macOS is F_FULLFSYNC, which asks
// the drive to write its own cache to the media; macOS's fdatasync, like
// its fsync, leaves the data in that cache, so it would not make the data
// durable.
func syncData(f *os.File) error { return f.Sync() }
