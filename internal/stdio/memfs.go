package stdio

import (
	"bytes"
	"path"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/nomi-language/nomi/rt"
)

// Memory is an in-memory file system: the browser's, the tour's, and the
// sandbox `fs_testing.run` installs. It answers the io.Error the operating
// system's backend answers for the same operation, which fs_testing's
// conformance suite checks by running the same rules against both.
//
// Paths are absolute inside it once resolved against its working directory
// (cwd). Parent directories of a seeded file exist. Besides the files it
// keeps what a test asks about: each operation in order (Log), the handles
// still open (OpenHandles), and the failures to inject (Fail).
type Memory struct {
	mu    sync.Mutex
	cwd   string
	nodes map[string]*memNode
	log   []string
	// open is each handle not yet closed, by an id that keeps its order.
	open     map[int]string
	nextOpen int
	failures []*memFailure
	temps    int
}

type memNode struct {
	dir      bool
	data     []byte
	modified int64
	mode     int64
}

// Operation is what a Failure matches: std/fs_testing's `Operation`, by
// position in its declaration, from 1.
type Operation int64

const (
	// OpRead is opening a file to read it.
	OpRead Operation = iota + 1
	// OpWrite is writing data to a file opened for writing.
	OpWrite
	// OpCreate is opening a file to write it, and making a directory.
	OpCreate
	// OpRemove is remove and remove_all.
	OpRemove
	// OpRename matches the path renamed from.
	OpRename
	// OpList is listing a directory.
	OpList
	// OpMetadata is metadata and exists?.
	OpMetadata
	// OpClose is closing a file opened to read or write.
	OpClose
)

type memFailure struct {
	path string
	op   Operation
	err  rt.IOError
	// nth fails only the nth matching operation, from 1; 0 fails every one.
	nth  int64
	seen int64
}

// NewMemory is an empty in-memory file system whose working directory is
// cwd, which exists, as does `/tmp`.
func NewMemory(cwd string) *Memory {
	if cwd == "" || cwd[0] != '/' {
		cwd = "/" + cwd
	}
	m := &Memory{cwd: path.Clean(cwd), nodes: map[string]*memNode{"/": {dir: true, mode: 0o755}}, open: map[int]string{}}
	m.mkdirAll(m.cwd)
	m.mkdirAll("/tmp")
	return m
}

// Put writes a file and the directories above it, as a seed or a sandbox
// does before a run. A relative path is under the working directory.
func (m *Memory) Put(p string, data []byte) {
	m.mu.Lock()
	defer m.mu.Unlock()
	abs := m.abs(p)
	m.mkdirAll(path.Dir(abs))
	m.nodes[abs] = &memNode{data: append([]byte(nil), data...), modified: now(), mode: 0o644}
}

// PutDir makes a directory and the directories above it.
func (m *Memory) PutDir(p string) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.mkdirAll(m.abs(p))
}

// Fail makes the nth operation op on p fail with err (every one when nth is
// 0). Failures match in the order they were added.
func (m *Memory) Fail(p string, op Operation, err rt.IOError, nth int64) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.failures = append(m.failures, &memFailure{path: m.abs(p), op: op, err: err, nth: nth})
}

// Files is every file, by absolute path.
func (m *Memory) Files() map[string][]byte {
	m.mu.Lock()
	defer m.mu.Unlock()
	out := map[string][]byte{}
	for p, n := range m.nodes {
		if !n.dir {
			out[p] = append([]byte(nil), n.data...)
		}
	}
	return out
}

// Relative is every file, by path relative to the working directory for a
// file under it and absolute for any other: what a page's `run` and the
// tour hand back.
func (m *Memory) Relative() map[string][]byte {
	out := map[string][]byte{}
	prefix := strings.TrimSuffix(m.cwd, "/") + "/"
	for p, data := range m.Files() {
		if rel, under := strings.CutPrefix(p, prefix); under {
			p = rel
		}
		out[p] = data
	}
	return out
}

// Cwd is the working directory.
func (m *Memory) Cwd() string { return m.cwd }

// Log is each operation as `<operation> <absolute path>`, in order.
func (m *Memory) Log() []string {
	m.mu.Lock()
	defer m.mu.Unlock()
	return append([]string(nil), m.log...)
}

// OpenHandles is the absolute path of each handle not yet closed, in the
// order they were opened.
func (m *Memory) OpenHandles() []string {
	m.mu.Lock()
	defer m.mu.Unlock()
	ids := make([]int, 0, len(m.open))
	for id := range m.open {
		ids = append(ids, id)
	}
	sort.Ints(ids)
	out := make([]string, len(ids))
	for i, id := range ids {
		out[i] = m.open[id]
	}
	return out
}

func now() int64 { return time.Now().UnixNano() }

// abs is p resolved against the working directory and cleaned. m.mu may be
// held or not; it reads only cwd.
func (m *Memory) abs(p string) string {
	if !strings.HasPrefix(p, "/") {
		p = m.cwd + "/" + p
	}
	return path.Clean(p)
}

// mkdirAll makes abs and its parents. m.mu is held, or m is being built.
func (m *Memory) mkdirAll(abs string) {
	if abs == "/" {
		return
	}
	m.mkdirAll(path.Dir(abs))
	if n, ok := m.nodes[abs]; !ok || !n.dir {
		m.nodes[abs] = &memNode{dir: true, modified: now(), mode: 0o755}
	}
}

// failure is the error an injected failure gives operation op on abs, if
// one matches. m.mu is held.
func (m *Memory) failure(op Operation, abs string) *rt.IOError {
	for _, f := range m.failures {
		if f.op != op || f.path != abs {
			continue
		}
		f.seen++
		if f.nth == 0 || f.seen == f.nth {
			e := f.err
			return &e
		}
	}
	return nil
}

func (m *Memory) record(op, abs string) { m.log = append(m.log, op+" "+abs) }

// lookup finds what is at abs. When nothing is, it answers NotADirectory
// for p when a directory above it is a file, else NotFound for p. m.mu is
// held.
func (m *Memory) lookup(p, abs string) (*memNode, *rt.IOError) {
	if n, ok := m.nodes[abs]; ok {
		return n, nil
	}
	return nil, m.absent(p, abs)
}

// absent is why nothing is at abs. m.mu is held.
func (m *Memory) absent(p, abs string) *rt.IOError {
	for dir := path.Dir(abs); dir != "/"; dir = path.Dir(dir) {
		if n, ok := m.nodes[dir]; ok {
			if !n.dir {
				return errOf(rt.TagIONotADirectory, p)
			}
			break
		}
	}
	return errOf(rt.TagIONotFound, p)
}

// parentFor checks that the directory abs would be made in exists, and
// answers NotFound naming it, as p's directory is written, when it does not.
// m.mu is held.
func (m *Memory) parentFor(p, abs string) *rt.IOError {
	dir := path.Dir(abs)
	n, ok := m.nodes[dir]
	if ok && n.dir {
		return nil
	}
	if ok {
		return errOf(rt.TagIONotADirectory, p)
	}
	if e := m.absent(p, dir); e.Tag == rt.TagIONotADirectory {
		return e
	}
	named := parentOf(p)
	if named == "" {
		named = "."
	}
	return errOf(rt.TagIONotFound, named)
}

// handle registers an open handle on abs and answers its close, which
// checks an injected Close failure. m.mu is held.
func (m *Memory) handle(abs string) func() error {
	id := m.nextOpen
	m.nextOpen++
	m.open[id] = abs
	closed := false
	return func() error {
		m.mu.Lock()
		defer m.mu.Unlock()
		if closed {
			return nil
		}
		closed = true
		delete(m.open, id)
		if e := m.failure(OpClose, abs); e != nil {
			return rt.IOFailure{E: *e}
		}
		return nil
	}
}

func (m *Memory) Open(p string) (rt.ReadSource, *rt.IOError) {
	m.mu.Lock()
	defer m.mu.Unlock()
	abs := m.abs(p)
	m.record("read", abs)
	if e := m.failure(OpRead, abs); e != nil {
		return rt.ReadSource{}, e
	}
	n, e := m.lookup(p, abs)
	if e != nil {
		return rt.ReadSource{}, e
	}
	if n.dir {
		return rt.ReadSource{}, errOf(rt.TagIOIsADirectory, p)
	}
	return rt.ReadSource{Name: p, R: bytes.NewReader(append([]byte(nil), n.data...)), Close: m.handle(abs)}, nil
}

// memSink writes a file of m: into the node as each write is made, or, for
// an atomic write, into a buffer the close puts in place.
type memSink struct {
	m       *Memory
	p, abs  string
	atomic  bool
	pending []byte
}

func (s *memSink) Write(b []byte) (int, error) {
	s.m.mu.Lock()
	defer s.m.mu.Unlock()
	if e := s.m.failure(OpWrite, s.abs); e != nil {
		return 0, rt.IOFailure{E: *e}
	}
	if s.atomic {
		s.pending = append(s.pending, b...)
		return len(b), nil
	}
	n, ok := s.m.nodes[s.abs]
	if !ok || n.dir {
		// Removed while open: the bytes go nowhere, as on a disk.
		return len(b), nil
	}
	n.data = append(n.data, b...)
	n.modified = now()
	return len(b), nil
}

func (m *Memory) Create(p string, mode WriteMode) (rt.WriteSink, *rt.IOError) {
	m.mu.Lock()
	defer m.mu.Unlock()
	abs := m.abs(p)
	m.record("write", abs)
	if e := m.failure(OpCreate, abs); e != nil {
		return rt.WriteSink{}, e
	}
	if e := m.parentFor(p, abs); e != nil {
		return rt.WriteSink{}, e
	}
	n, exists := m.nodes[abs]
	if exists && n.dir {
		return rt.WriteSink{}, errOf(rt.TagIOIsADirectory, p)
	}
	sink := &memSink{m: m, p: p, abs: abs}
	switch mode {
	case New:
		if exists {
			return rt.WriteSink{}, errOf(rt.TagIOAlreadyExists, p)
		}
		m.nodes[abs] = &memNode{modified: now(), mode: 0o644}
	case Replace:
		if exists {
			n.data, n.modified = nil, now()
		} else {
			m.nodes[abs] = &memNode{modified: now(), mode: 0o644}
		}
	case Append:
		if !exists {
			m.nodes[abs] = &memNode{modified: now(), mode: 0o644}
		}
	case ReplaceAtomically:
		sink.atomic = true
	}
	release := m.handle(abs)
	closeFn := release
	abort := func() { _ = release() }
	if sink.atomic {
		closeFn = func() error {
			if err := release(); err != nil {
				return err
			}
			m.mu.Lock()
			defer m.mu.Unlock()
			if e := m.parentFor(p, abs); e != nil {
				return rt.IOFailure{E: *e}
			}
			mode := int64(0o644)
			if old, ok := m.nodes[abs]; ok {
				if old.dir {
					return rt.IOFailure{E: *errOf(rt.TagIOIsADirectory, p)}
				}
				mode = old.mode
			}
			m.nodes[abs] = &memNode{data: sink.pending, modified: now(), mode: mode}
			return nil
		}
	}
	return rt.WriteSink{Name: p, W: sink, Close: closeFn, Abort: abort, Unbuffered: true}, nil
}

func (m *Memory) List(dir string) ([]DirEntry, *rt.IOError) {
	m.mu.Lock()
	defer m.mu.Unlock()
	abs := m.abs(dir)
	m.record("list", abs)
	if e := m.failure(OpList, abs); e != nil {
		return nil, e
	}
	n, e := m.lookup(dir, abs)
	if e != nil {
		return nil, e
	}
	if !n.dir {
		return nil, errOf(rt.TagIONotADirectory, dir)
	}
	var out []DirEntry
	for p, child := range m.nodes {
		if p == abs || path.Dir(p) != abs {
			continue
		}
		kind := KindFile
		if child.dir {
			kind = KindDirectory
		}
		out = append(out, DirEntry{Name: path.Base(p), Kind: kind})
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Name < out[j].Name })
	return out, nil
}

func (m *Memory) CreateDir(p string, parents bool) *rt.IOError {
	m.mu.Lock()
	defer m.mu.Unlock()
	abs := m.abs(p)
	m.record("create_dir", abs)
	if e := m.failure(OpCreate, abs); e != nil {
		return e
	}
	if n, ok := m.nodes[abs]; ok {
		if parents && n.dir {
			return nil
		}
		return errOf(rt.TagIOAlreadyExists, p)
	}
	if parents {
		for dir := path.Dir(abs); dir != "/"; dir = path.Dir(dir) {
			if n, ok := m.nodes[dir]; ok {
				if !n.dir {
					return errOf(rt.TagIONotADirectory, p)
				}
				break
			}
		}
		m.mkdirAll(abs)
		return nil
	}
	if e := m.parentFor(p, abs); e != nil {
		return e
	}
	m.nodes[abs] = &memNode{dir: true, modified: now(), mode: 0o755}
	return nil
}

// children reports whether something is under the directory abs. m.mu is
// held.
func (m *Memory) children(abs string) bool {
	prefix := strings.TrimSuffix(abs, "/") + "/"
	for p := range m.nodes {
		if p != abs && strings.HasPrefix(p, prefix) {
			return true
		}
	}
	return false
}

func (m *Memory) Remove(p string) *rt.IOError {
	m.mu.Lock()
	defer m.mu.Unlock()
	abs := m.abs(p)
	m.record("remove", abs)
	if e := m.failure(OpRemove, abs); e != nil {
		return e
	}
	n, e := m.lookup(p, abs)
	if e != nil {
		return e
	}
	if n.dir && m.children(abs) {
		return errOf(rt.TagIODirectoryNotEmpty, p)
	}
	if abs == "/" {
		return &rt.IOError{Tag: rt.TagIOOther, Operation: "remove", Path: p, Code: "EBUSY"}
	}
	delete(m.nodes, abs)
	return nil
}

func (m *Memory) RemoveAll(p string) *rt.IOError {
	m.mu.Lock()
	defer m.mu.Unlock()
	abs := m.abs(p)
	m.record("remove_all", abs)
	if e := m.failure(OpRemove, abs); e != nil {
		return e
	}
	prefix := strings.TrimSuffix(abs, "/") + "/"
	for q := range m.nodes {
		if q != "/" && (q == abs || strings.HasPrefix(q, prefix)) {
			delete(m.nodes, q)
		}
	}
	return nil
}

func (m *Memory) Rename(from, to string) *rt.IOError {
	m.mu.Lock()
	defer m.mu.Unlock()
	src, dst := m.abs(from), m.abs(to)
	m.record("rename", src+" to "+dst)
	if e := m.failure(OpRename, src); e != nil {
		return e
	}
	n, e := m.lookup(from, src)
	if e != nil {
		return e
	}
	if e := m.parentFor(to, dst); e != nil {
		return e
	}
	if src == dst {
		return nil
	}
	if n.dir && strings.HasPrefix(dst, src+"/") {
		return &rt.IOError{Tag: rt.TagIOOther, Operation: "rename", Path: to, Code: "EINVAL"}
	}
	if old, ok := m.nodes[dst]; ok {
		switch {
		case old.dir && !n.dir:
			return errOf(rt.TagIOIsADirectory, to)
		case !old.dir && n.dir:
			return errOf(rt.TagIONotADirectory, to)
		case old.dir && m.children(dst):
			return errOf(rt.TagIODirectoryNotEmpty, to)
		}
	}
	moved := map[string]*memNode{}
	prefix := src + "/"
	for q, node := range m.nodes {
		if q == src || strings.HasPrefix(q, prefix) {
			moved[dst+strings.TrimPrefix(q, src)] = node
			delete(m.nodes, q)
		}
	}
	for q, node := range moved {
		m.nodes[q] = node
	}
	return nil
}

func (m *Memory) Stat(p string) (Info, *rt.IOError) {
	m.mu.Lock()
	defer m.mu.Unlock()
	abs := m.abs(p)
	m.record("metadata", abs)
	if e := m.failure(OpMetadata, abs); e != nil {
		return Info{}, e
	}
	n, e := m.lookup(p, abs)
	if e != nil {
		return Info{}, e
	}
	info := Info{Kind: KindFile, Size: int64(len(n.data)), Modified: n.modified, Mode: n.mode}
	if n.dir {
		info.Kind, info.Size = KindDirectory, 0
	}
	return info, nil
}

func (m *Memory) TempDir() string { return "/tmp" }

func (m *Memory) MakeTempDir() (string, *rt.IOError) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.mkdirAll("/tmp")
	for {
		m.temps++
		dir := "/tmp/nomi-" + strconv.Itoa(m.temps)
		if _, ok := m.nodes[dir]; !ok {
			m.record("create_dir", dir)
			m.nodes[dir] = &memNode{dir: true, modified: now(), mode: 0o700}
			return dir, nil
		}
	}
}

func (m *Memory) CurrentDir() (string, *rt.IOError) { return m.cwd, nil }
