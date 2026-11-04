package vmhost

// File records: a kept program's files, kept so that the next command over
// the program after an edit relowers only the edited files.
//
// Beside the program's record (cache.go), a load that keeps a program also
// keeps a record of its files (kind "files"): each project file's
// interface (analysis.StoredInterface), the SHA-256 of its text, its facts
// for the program's reductions over bodies (analysis.FileFacts), the
// program's lowering kept per file (irbuild.KeptLowering), the supply side
// of its missing-impl check (analysis.ProgramSupply), and the application
// types the program's check worked out. When the program's record misses because some of its files'
// texts changed, and nothing else did (no file added or removed, the
// manifest and every other input as they were: progcache's Changed),
// relink lowers just those files:
//
//   - each changed file's new interface must hash as its kept one did, so
//     no other file's check or lowering can differ;
//   - each is checked against the stored interfaces of the files it reads
//     (analysis.NewStoredInterfaces), with no diagnostic;
//   - the program's reductions over bodies (boot-only calls,
//     application-field roots, whole-file imports, missing impls) run over
//     the changed files' new facts and the others' stored ones
//     (analysis.ReduceFacts) and find nothing. For a program with an
//     application type, whose application-field roots no file's facts
//     answer, each changed file's body summary (analysis.BodySummary) must
//     also be the kept one, so the roots find nothing as the kept
//     program's did;
//   - each is lowered on its own and linked with the kept objects of the
//     others (irbuild.LowerFile), which declines whatever it cannot answer
//     as a whole lowering would.
//
// The program that links runs as a kept program does, after the same
// checks that it reaches nothing a machine cannot run. Both records are
// then written again for the new texts. Anything relink cannot do is a
// miss, and the command checks and lowers the whole program as it does
// with no cache. A file that declares keyword declarations (`message`,
// `noun`, `embed`) is never relowered alone, since what they expand to
// reads more than the file.

import (
	"bytes"
	"crypto/sha256"
	"encoding/gob"
	"errors"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync/atomic"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/irbuild"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// filesKind names the record of a program's files beside its load record.
const filesKind = "files"

// fileRecord is what the files record holds.
type fileRecord struct {
	Entry, Root string
	HasTests    bool
	AppTypes    []analysis.AppTypeName
	// Files are the project files by module key.
	Files map[string]keptFile
	// Kept is the program's lowering kept per file, encoded.
	Kept []byte
	// Supply is the supply side of the program's missing-impl check.
	Supply *analysis.ProgramSupply
}

// keptFile is one project file of a file record.
type keptFile struct {
	Iface analysis.StoredInterface
	// Sum is the SHA-256 of the file's text, and Body its body summary.
	Sum, Body [32]byte
	// Facts is the file's facts for the program's reductions over bodies.
	Facts *analysis.FileFacts
	// Keyword says the file declares keyword declarations.
	Keyword bool
}

const fileRecordMagic = "NOMIFILES2"

func (r *fileRecord) encode() []byte {
	var b bytes.Buffer
	b.WriteString(fileRecordMagic)
	if gob.NewEncoder(&b).Encode(r) != nil {
		return nil
	}
	return b.Bytes()
}

func decodeFileRecord(data []byte) (*fileRecord, error) {
	rest, ok := bytes.CutPrefix(data, []byte(fileRecordMagic))
	if !ok {
		return nil, errors.New("vmhost: not a file record")
	}
	r := &fileRecord{}
	if err := gob.NewDecoder(bytes.NewReader(rest)).Decode(r); err != nil {
		return nil, err
	}
	return r, nil
}

// relinks counts the programs this process relinked from file records, for
// tests.
var relinks atomic.Int64

// Relinks is how many programs this process linked from file records
// rather than checking and lowering the whole program.
func Relinks() int64 { return relinks.Load() }

// keepFiles writes p's file record beside its load record, when its front
// end can give its files' interfaces and its lowering can be kept.
func (p *Program) keepFiles(c *Cache) {
	if c.fileEntry() == nil {
		return
	}
	pi := p.prog.Interfaces()
	if pi == nil {
		return
	}
	stored, ok := pi.Stored()
	if !ok {
		return
	}
	kept, err := p.res.Keep()
	if err != nil {
		c.files.Logf("not kept: %v", err)
		return
	}
	rec := &fileRecord{Entry: p.prog.Entry().Path, Root: p.prog.Root, HasTests: p.prog.HasTests,
		Files: map[string]keptFile{}, Kept: kept.Encode()}
	if fa := p.prog.Entry().FA; fa != nil {
		for _, st := range fa.Program().AppTypes {
			rec.AppTypes = append(rec.AppTypes, analysis.AppTypeName{Origin: st.Origin, Name: st.Name})
		}
	}
	byPath := map[string]*irbuild.Module{}
	for i := range p.prog.Modules {
		byPath[p.prog.Modules[i].Path] = &p.prog.Modules[i]
	}
	project := map[string][]ast.Node{}
	entryKey := ""
	for key, si := range stored {
		m := byPath[si.Path]
		if m == nil || m.FA == nil {
			return
		}
		project[key] = m.Nodes
		if si.Path == rec.Entry {
			entryKey = key
		}
	}
	namer := analysis.NewFactsNamer(project, entryKey)
	for key, si := range stored {
		m := byPath[si.Path]
		data, err := os.ReadFile(si.Path)
		if err != nil {
			return
		}
		rec.Files[key] = keptFile{Iface: si, Sum: sha256.Sum256(data), Body: analysis.BodySummary(m.FA, m.Nodes),
			Keyword: declaresKeywords(m.Nodes), Facts: analysis.FileFactsOf(key, m.FA, m.Nodes, namer, len(rec.AppTypes) > 0)}
	}
	if fa := p.prog.Entry().FA; fa != nil {
		rec.Supply = analysis.SupplyOf(fa)
	}
	payload := rec.encode()
	if payload == nil {
		return
	}
	trees, files := p.inputs()
	c.files.Store(trees, files, payload)
}

// declaresKeywords reports whether nodes hold a keyword declaration's
// expansion.
func declaresKeywords(nodes []ast.Node) bool {
	for _, n := range nodes {
		switch d := n.(type) {
		case *ast.FuncDef:
			if d.Expansion != nil {
				return true
			}
		case *ast.OnceBinding:
			if d.Expansion != nil {
				return true
			}
		}
	}
	return false
}

// Relinked is the kept program relinked from its file records after some of
// its files' texts changed (relink), or false when the program's record
// holds it as its files are now or it cannot be relinked: what `nomi
// build` loads in place of checking and lowering the whole program.
func (c *Cache) Relinked(opts ...Option) (*Program, bool) {
	if c == nil || c.entry.Payload() != nil {
		return nil, false
	}
	cfg := newConfig(opts)
	if !cfg.cacheable() {
		return nil, false
	}
	return c.relink(cfg)
}

// relink is the kept program as its changed files make it now, or false:
// see the file comment.
func (c *Cache) relink(cfg config) (p *Program, ok bool) {
	if c == nil || c.fileEntry() == nil || irbuild.DeclinesPlanted() {
		return nil, false
	}
	prev := c.files.Previous()
	if prev == nil {
		return nil, false
	}
	why := ""
	defer func() {
		if r := recover(); r != nil {
			p, ok, why = nil, false, "a panic relinking"
		}
		if !ok && why != "" {
			c.files.Logf("not relinked: %s", why)
		}
	}()
	rec, err := decodeFileRecord(prev)
	if err != nil || rec.Entry != c.path {
		why = "the record does not read"
		return nil, false
	}
	paths, same := c.files.Changed()
	if !same || len(paths) == 0 {
		why = "files were added or removed, or no file changed"
		return nil, false
	}
	byPath := map[string]string{}
	for key, f := range rec.Files {
		byPath[f.Iface.Path] = key
	}
	var keys []string
	for _, path := range paths {
		key, ok := byPath[path]
		if !ok {
			why = path + " is not one of the program's files"
			return nil, false
		}
		if rec.Files[key].Keyword {
			why = path + " declares keyword declarations"
			return nil, false
		}
		keys = append(keys, key)
	}
	sort.Strings(keys)
	if hasTests, _ := frontend.FileDeclaresTests(c.path); hasTests != rec.HasTests {
		why = "the entry's tests came or went"
		return nil, false
	}
	fc, err := cfg.frontendConfig()
	if err != nil {
		return nil, false
	}
	fc.SourceBoundProvided = true
	fe := frontend.New(fc)
	sp, err := fe.StoredSource(c.path, frontend.Mode{Tests: rec.HasTests}, rec.AppTypes)
	if err != nil || filepath.Clean(sp.Root) != filepath.Clean(rec.Root) {
		why = "the program's root moved"
		return nil, false
	}
	ifaces := map[string]analysis.StoredInterface{}
	for key, f := range rec.Files {
		ifaces[key] = f.Iface
	}
	moved := map[string]bool{}
	sums := map[string][32]byte{}
	for _, key := range keys {
		path := rec.Files[key].Iface.Path
		data, err := os.ReadFile(path)
		if err != nil {
			return nil, false
		}
		sums[key] = sha256.Sum256(data)
		nodes, ok := sp.Source(key)
		if !ok || fe.SyntaxErrors() {
			why = path + " does not parse"
			return nil, false
		}
		fi := analysis.ExtractInterface(key, path, nodes)
		if fi.Hash != rec.Files[key].Iface.Hash {
			why = path + "'s interface changed"
			return nil, false
		}
		si := ifaces[key]
		si.Encoded = fi.Encode()
		moved[key] = !bytes.Equal(si.Encoded, rec.Files[key].Iface.Encoded)
		ifaces[key] = si
	}
	pi := analysis.NewStoredInterfaces(sp, ifaces)
	kept, err := irbuild.DecodeKeptLowering(rec.Kept)
	if err != nil {
		why = "the kept lowering does not read"
		return nil, false
	}
	var res *irbuild.Result
	newRec := *rec
	newRec.Files = map[string]keptFile{}
	for key, f := range rec.Files {
		newRec.Files[key] = f
	}
	checks := map[string]*analysis.FileCheck{}
	facts := map[string]*analysis.FileFacts{}
	entryKey := byPath[c.path]
	for key, f := range rec.Files {
		if f.Facts == nil {
			why = key + " has no facts"
			return nil, false
		}
		facts[key] = f.Facts
	}
	appTypes := len(rec.AppTypes) > 0
	var std analysis.StdContext
	for _, key := range keys {
		check := pi.Check(key)
		if len(check.Build)+len(check.Check)+len(check.EntryChecks)+len(check.FrontEnd) > 0 {
			why = key + " has diagnostics"
			return nil, false
		}
		if fe.SyntaxErrors() {
			why = "a file does not parse"
			return nil, false
		}
		if appTypes && analysis.BodySummary(check.FA, check.Nodes) != rec.Files[key].Body {
			why = key + "'s bodies call, read or demand something new, and the program has an application type"
			return nil, false
		}
		nodes := map[string][]ast.Node{key: check.Nodes}
		for k, n := range check.FileNodes {
			nodes[k] = n
		}
		facts[key] = analysis.FileFactsOf(key, check.FA, check.Nodes, analysis.NewFactsNamer(nodes, entryKey), appTypes)
		checks[key] = check
		if s, ok := analysis.StdContextOf(check.FA); ok {
			std = s
		} else {
			why = "the program is not built over the stdlib's base"
			return nil, false
		}
	}
	red := analysis.ReduceFacts(facts, rec.Supply, std)
	if !red.Clean(appTypes) {
		why = "the program's reductions over bodies find something"
		return nil, false
	}
	for _, key := range keys {
		check := checks[key]
		path := rec.Files[key].Iface.Path
		res, err = irbuild.LowerFile(irbuild.FileProgram(check, key, path, rec.Root, rec.HasTests), kept, moved[key])
		var fm *irbuild.FileMiss
		if errors.As(err, &fm) {
			why = fm.Why
			return nil, false
		}
		if err != nil {
			why = err.Error()
			return nil, false
		}
		if kept, err = res.Rekeep(kept); err != nil {
			return nil, false
		}
		f := newRec.Files[key]
		f.Iface, f.Sum, f.Facts = ifaces[key], sums[key], facts[key]
		if appTypes {
			f.Body = analysis.BodySummary(check.FA, check.Nodes)
		}
		newRec.Files[key] = f
	}
	prog := &irbuild.Program{
		Modules:  []irbuild.Module{{Path: c.path, Name: strings.TrimSuffix(filepath.Base(c.path), ".nomi")}},
		HasTests: rec.HasTests,
		Root:     rec.Root,
	}
	if rec.HasTests {
		src, err := os.ReadFile(c.path)
		if err != nil {
			return nil, false
		}
		nodes, err := parser.Parse(lexer.Lex(string(src)))
		if err != nil {
			return nil, false
		}
		prog.Modules[0].Nodes = nodes
	}
	p = newProgram(prog, res, map[string]string{}, cfg)
	if p.entry == nil && (p.HasMain() || rec.HasTests) || !p.runsClean() || p.Unsupported() != nil {
		why = "the program reaches something a machine cannot run"
		return nil, false
	}
	relinks.Add(1)
	c.files.Logf("relinked %d of %d files", len(keys), len(rec.Files))
	newRec.Kept = kept.Encode()
	trees, files := c.files.Inputs()
	if cfg.cacheable() {
		a := artifact{entry: c.path, root: rec.Root, hasTests: rec.HasTests}
		a.messages, a.nouns = p.messageTables()
		if p.HasMain() || rec.HasTests {
			if image, err := p.cacheImage(); err == nil {
				a.image = image
			}
		}
		c.entry.Store(trees, files, a.encode())
		if payload := newRec.encode(); payload != nil {
			c.files.Store(trees, files, payload)
		}
	}
	return p, true
}
