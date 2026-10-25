//go:build !(js && wasm)

// Package stdio is std/io's filesystem host implementation, and it is
// deliberately not in rt.
//
// `io.read_file` and `io.write_file` do not go into rt: rt is linked by
// everything that runs Nomi, and it makes no filesystem call. It holds the
// io.Error value (rt/ioerror.go), which is data, and the errno names
// (rt.ErrnoName), which standard input's errors use too.
// internal/stdlibbindings binds ReadFile and WriteFile as `RtFuncs` rows,
// in the `files` capability class.
//
// # Classification
//
// A Go error becomes the io.Error variant that names it (classify): absence
// is NotFound, an existing path AlreadyExists, a refusal PermissionDenied,
// and so on by errno, each carrying the path the program passed. What no
// variant names is `Other`, with Go's operation word (`open`, `read`) and the
// errno's name, never Go's prose. A write into a missing directory is
// NotFound naming the directory, which one extra stat on the failure path
// decides.
package stdio

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"unicode/utf8"

	"github.com/nomi-language/nomi/rt"
)

// ReadFile is std/io's `read_file`: the whole contents of path as text, or the
// failure that stopped it.
func ReadFile(path string) rt.Result[string, rt.IOError] {
	if e, bad := invalidPath(path); bad {
		return rt.Err[string](e)
	}
	data, err := os.ReadFile(path)
	if err != nil {
		return rt.Err[string](classify("read", path, err))
	}
	if !utf8.Valid(data) {
		return rt.Err[string](rt.IOError{Tag: rt.TagIOInvalidText, Path: path,
			Offset: int64(rt.InvalidUTF8Offset(string(data)))})
	}
	return rt.Ok[string, rt.IOError](string(data))
}

// WriteFile is std/io's `write_file`: content into path, replacing whatever was
// there. 0o644 is the mode; std declares no parameter for it.
func WriteFile(path, content string) rt.Result[rt.Unit, rt.IOError] {
	if e, bad := invalidPath(path); bad {
		return rt.Err[rt.Unit](e)
	}
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		e := classify("write", path, err)
		if e.Tag == rt.TagIONotFound {
			// The file does not have to exist; its directory does.
			if dir := filepath.Dir(path); missing(dir) {
				e.Path = dir
			}
		}
		return rt.Err[rt.Unit](e)
	}
	return rt.Ok[rt.Unit, rt.IOError](rt.Unit{})
}

// missing reports whether nothing is at path.
func missing(path string) bool {
	_, err := os.Stat(path)
	return errors.Is(err, fs.ErrNotExist)
}

// invalidPath is the InvalidPath error for a path no file can have.
func invalidPath(path string) (rt.IOError, bool) {
	switch {
	case path == "":
		return rt.IOError{Tag: rt.TagIOInvalidPath, Path: path, Reason: "the path is empty"}, true
	case strings.IndexByte(path, 0) >= 0:
		return rt.IOError{Tag: rt.TagIOInvalidPath, Path: path, Reason: "the path holds a NUL byte"}, true
	}
	return rt.IOError{}, false
}

// classify is the io.Error for err, a failure of operation op on path.
func classify(op, path string, err error) rt.IOError {
	tag := func(t uint8) rt.IOError { return rt.IOError{Tag: t, Path: path} }
	switch {
	case errors.Is(err, fs.ErrNotExist):
		return tag(rt.TagIONotFound)
	case errors.Is(err, fs.ErrExist):
		return tag(rt.TagIOAlreadyExists)
	case errors.Is(err, fs.ErrPermission):
		return tag(rt.TagIOPermissionDenied)
	}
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
			return rt.IOError{Tag: rt.TagIOTooManyOpen}
		case syscall.EPIPE:
			return rt.IOError{Tag: rt.TagIOBrokenPipe}
		case syscall.ETIMEDOUT:
			return rt.IOError{Tag: rt.TagIOTimedOut}
		}
	}
	var pe *fs.PathError
	if errors.As(err, &pe) && pe.Op != "" {
		op = pe.Op
	}
	return rt.IOError{Tag: rt.TagIOOther, Operation: op, Path: path, Code: rt.ErrnoName(err)}
}
