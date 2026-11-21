// Package stdio is std/fs's file system host implementation, and it is
// deliberately not in rt.
//
// std/fs, std/path and std/fs/testing are lowered with each program. std/fs
// crosses through the internal module std/fs/host (the `files` class) to a
// Backend here. std/path cleans, joins and splits with Go's path package
// through std/path/host (rt/path.go, pure, so a typed literal's handler may
// reach it); `extension`, `stem` (no leading dot, none for `.bashrc`),
// `is_absolute` (drives too), `relative` and `matches` (`**`, the
// hidden-name rule) are Nomi.
//
// rt is linked by everything that runs Nomi, and it makes no file system
// call. It holds the io.Error value (rt/ioerror.go), the stream handles
// (rt/streams.go) and a slot on each frame for the file system a call
// reaches (rt/files.go), which is opaque to it. This package fills the
// slot: a Backend is a file system, and every std/fs crossing (fs.go) asks
// the frame for its backend and calls it.
//
// # Backends
//
//   - The operating system's (osfs.go), over Go's os package: one
//     implementation for the whole disk and for an *os.Root inside
//     `fs.within`. It is the default of every native build and of wasip1,
//     where WASI's preopened directories decide what it reaches.
//   - Memory (memfs.go): a map-backed file system with handles, which
//     resolves symlinks a name at a time. It is the default of a js/wasm
//     build (the browser, Go's Node loader, the tour), where Go's os calls
//     answer ENOSYS, and it is the sandbox `std::fs::testing.run` installs
//     (sandbox.go). One implementation serves both, so the browser and the
//     tests cannot drift.
//
// A machine's default is the host's (rt.WithFiles; vmhost.WithFileSystem),
// else this build's (defaultBackend). `std::fs::testing.run` and `fs.within`
// replace it for their body (rt.EnterFiles); tasks inherit it as they
// inherit `io.capture`. `nomi test`, in process and in a Go FFI wrapper,
// gives a test file the disk with its working directory at its module root.
//
// `std::fs::testing.conformance` holds the memory backend to the disk, and std's
// tests run it against both. A test that touches the disk uses a directory
// from `fs.make_temp_dir` with `defer fs.remove_all_quietly(dir)`, or a Go
// `t.TempDir()`.
//
// # Syncs and locks
//
// A File's source (rt.FileSource) says how the file is made durable and how
// its handle locks a range of its bytes; rt keeps the handle, refuses an
// exclusive lock on one opened only to read, and waits for a lock by asking
// again (rt.FileLock). Each backend answers the asking once:
//
//   - On Linux and macOS (osfile_ofd.go) a sync is Go's Sync, which on macOS
//     is F_FULLFSYNC, and a data sync is fdatasync on Linux and fsync(2) on
//     macOS, which leaves the data in the drive's cache. A lock is an open file description lock
//     (F_OFD_SETLK), which belongs to the handle: two handles in one
//     process exclude each other as two processes do, and the kernel drops
//     a handle's locks when it closes.
//   - On Windows (osfile_windows.go) a sync is FlushFileBuffers and a lock
//     LockFileEx, which belongs to the handle too but is mandatory, stacks
//     rather than replacing a lock on the same bytes, and unlocks only a
//     range exactly as it was locked. A directory has no flush there, so
//     `fs.sync_dir` checks the directory and returns.
//   - In memory, and on wasip1's disk, where WASI has no locks, the process
//     keeps the locks itself (locks.go), by the same rules as the open file
//     description locks, so the sandbox answers as the disk does on Linux
//     and macOS; `testing.conformance` holds the two to the same rules.
//     Memory has nothing to make durable, and a sync there fails only as a
//     Failure on `Operation.Sync` says.
//
// # Paths
//
// A Nomi path is a String that uses `/` on every operating system
// (ospath.go). Every error names the path as the program passed it.
//
// # Classification
//
// The operating system backend turns a Go error into the io.Error variant
// that names it (classify): absence is NotFound, an existing path
// AlreadyExists, a refusal PermissionDenied, and so on by errno, each
// carrying the path the program passed. What no variant names is `Other`,
// with Go's operation word (`open`, `read`) and the errno's name, never Go's
// prose. A write into a missing directory is NotFound naming the directory.
// The memory backend answers the same variants itself.
package stdio
