package rt

import "context"

// The file system std/fs reaches, as a slot rt carries and never opens.
//
// rt makes no file system call (internal/stdio does), so the backend is an
// opaque value here: internal/stdio's Backend, which rt does not import. A
// machine's default comes from its host on the context its frames are built
// over (WithFiles): `nomi run` and a built executable leave it unset, which
// stdio reads as the operating system's, and the browser and the tour
// install an in-memory one. `fs_testing.run` replaces it for the dynamic
// extent of one call (EnterFiles), as `io.capture` replaces stdin and
// stdout, so tasks spawned inside inherit the replacement with the rest of
// the spawner's frame, and a nested run takes over for its own call.

type filesKey struct{}

// WithFiles answers ctx carrying files as the file system every frame built
// over it reaches, unless a call replaces it.
func WithFiles(ctx context.Context, files any) context.Context {
	return context.WithValue(ctx, filesKey{}, files)
}

// EnterFiles returns the frame a call runs on with files as its file system:
// a child of parent that carries it, and every frame and task derived from
// it does too.
func EnterFiles(parent *Frame, files any) *Frame {
	child := *parent
	child.files = files
	return &child
}

// FilesOf is the file system the frame reaches: the innermost replacement
// (EnterFiles), else the machine's (WithFiles), else nil, which stdio reads
// as the default for the build.
func FilesOf(fr *Frame) any {
	if fr == nil {
		return nil
	}
	if fr.files != nil {
		return fr.files
	}
	if fr.ctx != nil {
		return fr.ctx.Value(filesKey{})
	}
	return nil
}

// FilesReplaced reports whether a call on fr's lineage replaced the file
// system (EnterFiles): a debugger replays such a call's file operations
// rather than answering them from its recording, since the replacement is
// rebuilt by the replay.
func (fr *Frame) FilesReplaced() bool { return fr != nil && fr.files != nil }

// FileSandbox is std/fs_testing's sandbox as the file system a call runs
// against: internal/stdio's in-memory backend, which rt carries and does not
// name. `fs_testing.run` builds one, runs its body on a frame that reaches
// it (EnterFiles), and reads the files, the log and the open handles back.
type FileSandbox struct{ files any }

// NewFileSandbox wraps files, a backend, as a sandbox value.
func NewFileSandbox(files any) FileSandbox { return FileSandbox{files: files} }

// Files is the backend the sandbox wraps.
func (s FileSandbox) Files() any { return s.files }
