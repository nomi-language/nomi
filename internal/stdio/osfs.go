//go:build !(js && wasm)

package stdio

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"syscall"

	"github.com/nomi-language/nomi/rt"
)

// OS is the operating system's file system, over Go's os package. Paths
// cross it through ospath.go, so a program writes `/` on every system.
type OS struct{}

// defaultBackend is a native build's file system: the operating system's.
func defaultBackend() Backend { return OS{} }

func (OS) Open(path string) (rt.ReadSource, *rt.IOError) {
	f, err := os.Open(toOS(path))
	if err != nil {
		return rt.ReadSource{}, classify("open", path, err)
	}
	if info, err := f.Stat(); err == nil && info.IsDir() {
		_ = f.Close()
		return rt.ReadSource{}, errOf(rt.TagIOIsADirectory, path)
	}
	return rt.ReadSource{Name: path, R: f, Close: f.Close, Fail: failer(path)}, nil
}

func (OS) Create(path string, mode WriteMode) (rt.WriteSink, *rt.IOError) {
	native := toOS(path)
	if mode == ReplaceAtomically {
		return createAtomically(path, native)
	}
	flags := os.O_WRONLY | os.O_CREATE
	switch mode {
	case Replace:
		flags |= os.O_TRUNC
	case Append:
		flags |= os.O_APPEND
	case New:
		flags |= os.O_EXCL
	}
	f, err := os.OpenFile(native, flags, 0o644)
	if err != nil {
		return rt.WriteSink{}, writeFailure("open", path, err)
	}
	return rt.WriteSink{Name: path, W: f, Close: f.Close, Fail: failer(path)}, nil
}

// createAtomically writes a temporary file in path's directory and renames it
// over path when the write is closed, so a reader sees the old contents or
// the new, never part of either. The new file keeps the old one's
// permissions, or 0o644.
func createAtomically(path, native string) (rt.WriteSink, *rt.IOError) {
	if info, err := os.Stat(native); err == nil && info.IsDir() {
		return rt.WriteSink{}, errOf(rt.TagIOIsADirectory, path)
	}
	perm := fs.FileMode(0o644)
	if info, err := os.Stat(native); err == nil {
		perm = info.Mode().Perm()
	}
	dir, base := filepath.Split(native)
	if dir == "" {
		dir = "."
	}
	f, err := os.CreateTemp(dir, "."+base+".tmp-*")
	if err != nil {
		return rt.WriteSink{}, writeFailure("open", path, err)
	}
	tmp := f.Name()
	commit := func() error {
		if err := f.Sync(); err != nil {
			_ = f.Close()
			_ = os.Remove(tmp)
			return err
		}
		if err := f.Close(); err != nil {
			_ = os.Remove(tmp)
			return err
		}
		if err := os.Chmod(tmp, perm); err != nil {
			_ = os.Remove(tmp)
			return err
		}
		if err := os.Rename(tmp, native); err != nil {
			_ = os.Remove(tmp)
			return err
		}
		return nil
	}
	abort := func() {
		_ = f.Close()
		_ = os.Remove(tmp)
	}
	return rt.WriteSink{Name: path, W: f, Close: commit, Abort: abort, Fail: failer(path)}, nil
}

func (OS) List(dir string) ([]DirEntry, *rt.IOError) {
	entries, err := os.ReadDir(toOS(dir))
	if err != nil {
		return nil, classify("readdir", dir, err)
	}
	out := make([]DirEntry, len(entries))
	for i, e := range entries {
		out[i] = DirEntry{Name: fromOSName(e.Name()), Kind: kindOf(e.Type())}
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Name < out[j].Name })
	return out, nil
}

func (OS) CreateDir(path string, parents bool) *rt.IOError {
	native := toOS(path)
	if parents {
		if err := os.MkdirAll(native, 0o755); err != nil {
			return classify("mkdir", path, err)
		}
		return nil
	}
	if err := os.Mkdir(native, 0o755); err != nil {
		return writeFailure("mkdir", path, err)
	}
	return nil
}

func (OS) Remove(path string) *rt.IOError {
	if err := os.Remove(toOS(path)); err != nil {
		return classify("remove", path, err)
	}
	return nil
}

func (OS) RemoveAll(path string) *rt.IOError {
	if err := os.RemoveAll(toOS(path)); err != nil {
		return classify("remove", path, err)
	}
	return nil
}

func (OS) Rename(from, to string) *rt.IOError {
	nativeFrom, nativeTo := toOS(from), toOS(to)
	if _, err := os.Lstat(nativeFrom); err != nil {
		return classify("rename", from, err)
	}
	if err := os.Rename(nativeFrom, nativeTo); err != nil {
		return writeFailure("rename", to, err)
	}
	return nil
}

func (OS) Stat(path string) (Info, *rt.IOError) {
	info, err := os.Stat(toOS(path))
	if err != nil {
		return Info{}, classify("stat", path, err)
	}
	return Info{Kind: kindOf(info.Mode().Type()), Size: info.Size(), Modified: info.ModTime().UnixNano(),
		Mode: int64(info.Mode().Perm())}, nil
}

func (OS) TempDir() string { return fromOS(os.TempDir()) }

func (OS) MakeTempDir() (string, *rt.IOError) {
	dir, err := os.MkdirTemp("", "nomi-")
	if err != nil {
		return "", classify("mkdir", fromOS(os.TempDir()), err)
	}
	return fromOS(dir), nil
}

func (OS) CurrentDir() (string, *rt.IOError) {
	dir, err := os.Getwd()
	if err != nil {
		return "", classify("getwd", ".", err)
	}
	return fromOS(dir), nil
}

func kindOf(t fs.FileMode) Kind {
	switch {
	case t.IsRegular():
		return KindFile
	case t.IsDir():
		return KindDirectory
	case t&fs.ModeSymlink != 0:
		return KindSymlink
	}
	return KindOther
}

// failer classifies a read's or a write's failure on path.
func failer(path string) func(string, error) rt.IOError {
	return func(op string, err error) rt.IOError { return *classify(op, path, err) }
}

// writeFailure is classify for an operation that makes something at path:
// when it is NotFound, the file need not exist, its directory must, so the
// error names the directory that is missing.
func writeFailure(op, path string, err error) *rt.IOError {
	e := classify(op, path, err)
	if e.Tag == rt.TagIONotFound {
		if dir := parentOf(path); dir != "" && missing(dir) {
			e.Path = dir
		}
	}
	return e
}

// missing reports whether nothing is at path.
func missing(path string) bool {
	_, err := os.Stat(toOS(path))
	return errors.Is(err, fs.ErrNotExist)
}

// classify is the io.Error for err, a failure of operation op on path. The
// errno decides first, since Go's fs.ErrExist also matches ENOTEMPTY.
func classify(op, path string, err error) *rt.IOError {
	tag := func(t uint8) *rt.IOError { return errOf(t, path) }
	var errno syscall.Errno
	if errors.As(err, &errno) {
		switch errno {
		case syscall.EISDIR:
			return tag(rt.TagIOIsADirectory)
		case syscall.ENOTDIR:
			return tag(rt.TagIONotADirectory)
		case syscall.ENOTEMPTY:
			return tag(rt.TagIODirectoryNotEmpty)
		case syscall.ENOSPC:
			return tag(rt.TagIONoSpace)
		case syscall.EROFS:
			return tag(rt.TagIOReadOnly)
		case syscall.EMFILE, syscall.ENFILE:
			return &rt.IOError{Tag: rt.TagIOTooManyOpen}
		case syscall.EPIPE:
			return &rt.IOError{Tag: rt.TagIOBrokenPipe}
		case syscall.ETIMEDOUT:
			return &rt.IOError{Tag: rt.TagIOTimedOut}
		}
	}
	switch {
	case errors.Is(err, fs.ErrNotExist):
		return tag(rt.TagIONotFound)
	case errors.Is(err, fs.ErrExist):
		return tag(rt.TagIOAlreadyExists)
	case errors.Is(err, fs.ErrPermission):
		return tag(rt.TagIOPermissionDenied)
	case errors.Is(err, fs.ErrClosed):
		return &rt.IOError{Tag: rt.TagIOClosed}
	}
	var pe *fs.PathError
	if errors.As(err, &pe) && pe.Op != "" {
		op = pe.Op
	}
	var le *os.LinkError
	if errors.As(err, &le) && le.Op != "" {
		op = le.Op
	}
	return &rt.IOError{Tag: rt.TagIOOther, Operation: op, Path: path, Code: rt.ErrnoName(err)}
}
