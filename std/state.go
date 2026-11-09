package std

import (
	"encoding/binary"
	"errors"
	"hash/crc32"
	"os"
	"path/filepath"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/artifactcache"
	"github.com/nomi-language/nomi/internal/ast"
)

// The base modules' state is the stdlib built from its base modules'
// interfaces (stdBaseModules and what they import), with its facts
// installed and its base formed, as analysis.EncodeStdState writes it: a
// process that reads it skips the sweeps over the base modules' interfaces
// and the base (analysis package doc, "The stdlib's state").
//
// It sits beside the artifact it was built from in the artifact cache
// (`<cache>/std/<hash>.state`), and names that artifact by its checksum
// (stdArtifact.sum). Only a process whose build of the base modules was its
// first build writes it, since the build installs the canonical std types
// for the process (analysis.EncodeStdState), so the process that makes an
// artifact, which analyzes the stdlib from source first, writes none, and
// the next process, which builds the base modules from the artifact, does.
// A state that does not read back is ignored, and the next process to build
// the base modules writes it again. NOMI_DEBUG_STD_BUNDLE=1 says why one
// was not read.
//
// The layout: magic "NOMISTDS", the artifact's head (thisStdArtifactHead),
// the artifact's checksum, the CRC-32 of the rest, then the rest, the
// encoded state.
const stdStateMagic = "NOMISTDS"

// state is lib, a snapshot of a stdlib built from its interfaces, as
// analysis.EncodeStdState writes it, with its base formed, and the
// directory its files are in.
func (lib *StdLib) state() (analysis.StdState, string) {
	ifaces := make(map[string][]ast.Node, len(lib.Files))
	for name := range lib.Files {
		ifaces[name] = lib.deferred.iface[name]
	}
	st := analysis.StdState{Files: lib.Files, Nodes: lib.Nodes, Ifaces: ifaces, Base: lib.stdBase(), Errors: lib.Errors}
	return st, filepath.Dir(lib.Files["prelude"].FilePath)
}

// stdStatePath is where the state of this binary's artifact is cached, or
// "".
func stdStatePath() string {
	path := stdArtifactPath()
	if path == "" {
		return ""
	}
	return strings.TrimSuffix(path, ".iface") + ".state"
}

func (c *stdCore) stateHead() []byte {
	head := append([]byte(stdStateMagic), thisStdArtifactHead()...)
	return binary.LittleEndian.AppendUint32(head, c.art.sum)
}

// keepState writes lib's state, lib being c's base modules just built,
// unless this process may not write it (analysis.EncodeStdState) or the
// cache has one already.
func (c *stdCore) keepState(lib *StdLib) {
	path := stdStatePath()
	if path == "" {
		return
	}
	st, dir := lib.state()
	data, err := analysis.EncodeStdState(st, dir)
	if err != nil {
		stdArtifactDebug("no state kept: %v", err)
		return
	}
	out := c.stateHead()
	out = binary.LittleEndian.AppendUint32(out, crc32.ChecksumIEEE(data))
	out = append(out, data...)
	if err := artifactcache.WriteFile(path, out); err != nil {
		stdArtifactDebug("writing %s: %v", path, err)
		return
	}
	artifactcache.Prune(filepath.Dir(path), filepath.Base(path), stdArtifactUnused)
}

// fromState makes c's base modules from the cached state, and reports
// whether it did.
func (c *stdCore) fromState() bool {
	path := stdStatePath()
	if path == "" {
		return false
	}
	data, err := os.ReadFile(path)
	if err != nil {
		return false
	}
	if err := c.readState(data); err != nil {
		stdArtifactDebug("%s not used: %v", path, err)
		return false
	}
	if info, err := os.Stat(path); err == nil {
		artifactcache.Touch(path, info)
	}
	c.fromStateFile = true
	return true
}

func (c *stdCore) readState(data []byte) error {
	head := c.stateHead()
	if len(data) < len(head)+4 || string(data[:len(head)]) != string(head) {
		return errors.New("made from another artifact")
	}
	data = data[len(head):]
	sum := binary.LittleEndian.Uint32(data)
	data = data[4:]
	if crc32.ChecksumIEEE(data) != sum {
		return errors.New("checksum mismatch")
	}
	dir, err := stdlibRoot()
	if err != nil {
		return err
	}
	st, err := analysis.DecodeStdState(data, dir, c.load)
	if err != nil {
		return err
	}
	prelude := st.Files["prelude"]
	if prelude == nil || prelude.FilePath != filepath.Join(dir, "prelude.nomi") {
		return errors.New("its prelude is not where a build finds it")
	}
	lib := &StdLib{
		Modules:      make(map[string]*analysis.Scope, len(st.Files)),
		Files:        st.Files,
		Nodes:        st.Nodes,
		SyntaxErrors: c.art.syntax,
		Errors:       st.Errors,
		Base:         st.Base,
		Primitives:   prelude.ModuleScope,
		deferred:     c.deferred,
		core:         c,
		baseOnce:     new(sync.Once),
	}
	lib.baseOnce.Do(func() {})
	for name, fa := range st.Files {
		lib.Modules[name] = fa.ModuleScope
		c.deferred.iface[name] = st.Ifaces[name]
	}
	c.cur.Store(lib)
	return nil
}
