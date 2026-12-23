package analysis

import (
	"errors"
	"fmt"
	"slices"
	"sort"

	"github.com/nomi-language/nomi/internal/ast/astcodec"
)

// StdFacts is what the stdlib's bodies tell a program's check, worked out
// once from a check of every module's bodies and kept beside the modules'
// interfaces (std.Shared), so that a process which builds the stdlib from
// its interfaces reads none of its bodies:
//
//   - each module's diagnostics, as std.Load gathers them;
//   - the conformance demands each module's bodies add to its declarations'
//     (its ImplManifest), which a program's missing-impl and whole-file
//     import checks fold (StdBase).
//
// Positions name a module by its name; the files a module's positions name
// are mapped to and from a portable name by the caller (std.ImageName).
type StdFacts struct {
	// Errors holds each module's diagnostics, by module name.
	Errors map[string][]TypeError
	// manifests holds each module's body demands, by module name.
	manifests map[string][]factRecording
}

// factRecording is one recording a module's bodies add to its manifest.
type factRecording struct {
	iface, typeName string
	rec             Recording
}

// ComputeStdFacts works out the stdlib's facts from full, its analyses from
// source by module name (std.Load), with errs its diagnostics, for decls, its
// analyses by module name built from its interfaces
// (BuildStdDeclarations), whose bodies are unchecked. Each module's body
// demands are those of full's manifest past what decls' declarations demand.
func ComputeStdFacts(full, decls map[string]*FileAnalysis, errs map[string][]TypeError) (*StdFacts, error) {
	f := &StdFacts{Errors: map[string][]TypeError{}, manifests: map[string][]factRecording{}}
	for name, es := range errs {
		if len(es) > 0 {
			f.Errors[name] = slices.Clone(es)
		}
	}
	names := sortedFileNames(full)
	for _, name := range names {
		fa := full[name]
		declared := decls[name]
		if declared == nil {
			return nil, fmt.Errorf("std/%s was not built from its interface", name)
		}
		for _, iface := range sortedKeys(fa.ImplManifest) {
			for _, typeName := range sortedKeys(fa.ImplManifest[iface]) {
				recs := fa.ImplManifest[iface][typeName]
				decl := declared.ImplManifest[iface][typeName]
				if len(decl) > len(recs) || !sameRecordings(decl, recs[:len(decl)]) {
					return nil, fmt.Errorf("std/%s: the bodies' demands for %s %s do not follow the declarations'", name, iface, typeName)
				}
				for _, rec := range recs[len(decl):] {
					f.manifests[name] = append(f.manifests[name], factRecording{iface: iface, typeName: typeName, rec: rec})
				}
			}
		}
	}
	return f, nil
}

// Install gives files, the stdlib's analyses by module name built from its
// interfaces, what f says of their bodies: each module's manifest is its
// declarations' with its bodies' demands after them. It answers an error,
// and changes nothing, when f names a module files lack.
func (f *StdFacts) Install(files map[string]*FileAnalysis) error {
	return f.InstallModules(files, sortedFileNames(files))
}

// InstallModules is Install for modules alone, files' analyses by name of
// a stdlib built a module at a time: files holds modules and every module
// they import, and each of modules takes its facts.
func (f *StdFacts) InstallModules(files map[string]*FileAnalysis, modules []string) error {
	installing := make(map[string]bool, len(modules))
	for _, name := range modules {
		installing[name] = true
	}
	for name := range f.manifests {
		if installing[name] && (files[name] == nil || files[name].keptDecls() == nil) {
			return fmt.Errorf("std/%s was not built from its interface", name)
		}
	}
	for _, name := range modules {
		fa := files[name]
		if fa == nil {
			return fmt.Errorf("std/%s was not built", name)
		}
		if fa.keptDecls() == nil {
			return fmt.Errorf("std/%s was not built from its interface", name)
		}
		m := cloneManifest(fa.keptDecls().manifest)
		for _, r := range f.manifests[name] {
			if m == nil {
				m = map[string]map[string][]Recording{}
			}
			if m[r.iface] == nil {
				m[r.iface] = map[string][]Recording{}
			}
			m[r.iface][r.typeName] = append(m[r.iface][r.typeName], r.rec)
		}
		fa.ImplManifest = m
	}
	return nil
}

// sameRecordings reports whether a and b hold the same recordings, a
// derive's context compared by value: the two analyses each made their own.
func sameRecordings(a, b []Recording) bool {
	return slices.EqualFunc(a, b, func(x, y Recording) bool {
		if (x.Derive == nil) != (y.Derive == nil) || x.Derive != nil && *x.Derive != *y.Derive {
			return false
		}
		x.Derive, y.Derive = nil, nil
		return x == y
	})
}

func sortedFileNames(files map[string]*FileAnalysis) []string {
	names := make([]string, 0, len(files))
	for name := range files {
		names = append(names, name)
	}
	sort.Strings(names)
	return names
}

func sortedKeys[V any](m map[string]V) []string {
	keys := make([]string, 0, len(m))
	for k := range m {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	return keys
}

// stdFactsVersion versions Encode's layout.
const stdFactsVersion = 9

// Encode writes f, naming each file a position names by fileName.
func (f *StdFacts) Encode(fileName func(string) string) []byte {
	e := astcodec.NewEncoder()
	e.Uint(stdFactsVersion)
	pos := func(p Pos) {
		e.String(fileName(p.File))
		e.Uint(uint64(p.Line))
		e.Uint(uint64(p.Col))
	}
	errNames := sortedKeys(f.Errors)
	e.Uint(uint64(len(errNames)))
	for _, name := range errNames {
		e.String(name)
		e.Uint(uint64(len(f.Errors[name])))
		for _, te := range f.Errors[name] {
			e.Int(int64(te.Line))
			e.Int(int64(te.Col))
			e.Int(int64(te.EndLine))
			e.Int(int64(te.EndCol))
			e.String(te.Message)
			e.Uint(uint64(len(te.Hints)))
			for _, h := range te.Hints {
				e.String(h)
			}
			e.String(te.Code)
			e.Uint(uint64(len(te.Args)))
			for _, a := range te.Args {
				e.String(a)
			}
			e.String(fileName(te.File))
		}
	}
	names := sortedKeys(f.manifests)
	e.Uint(uint64(len(names)))
	for _, name := range names {
		e.String(name)
		e.Uint(uint64(len(f.manifests[name])))
		for _, r := range f.manifests[name] {
			e.String(r.iface)
			e.String(r.typeName)
			pos(r.rec.Pos)
			e.Int(int64(r.rec.Kind))
			e.Bool(r.rec.Derive != nil)
			if d := r.rec.Derive; d != nil {
				e.String(d.Iface)
				e.String(d.TypeName)
				pos(d.DerivePos)
				e.String(d.FieldName)
				pos(d.FieldPos)
				e.String(d.NoEquality)
			}
			e.String(r.rec.Op)
			e.String(r.rec.TypeOrigin)
			e.String(r.rec.IfaceOrigin)
			e.String(r.rec.IfaceTypeParams)
			e.String(r.rec.Callee)
			e.String(r.rec.Param)
			e.Int(int64(r.rec.Arg))
			e.String(r.rec.Tag)
			b := r.rec.Bound
			e.String(b.Receiver)
			e.String(b.Iface)
			e.String(b.Param)
			e.String(b.Bound)
		}
	}
	return e.Bytes()
}

// DecodeStdFacts reads what Encode wrote, naming each file a position names
// by filePath, Encode's fileName's inverse.
func DecodeStdFacts(data []byte, filePath func(string) string) (*StdFacts, error) {
	d := astcodec.NewDecoder(data)
	f := &StdFacts{Errors: map[string][]TypeError{}, manifests: map[string][]factRecording{}}
	ok := false
	err := d.Run(func() {
		if d.Uint() != stdFactsVersion {
			return
		}
		pos := func() Pos {
			p := Pos{File: d.String()}
			if p.File != "" {
				p.File = filePath(p.File)
			}
			p.Line, p.Col = int(d.Uint()), int(d.Uint())
			return p
		}
		for n := d.Uint(); n > 0; n-- {
			name := d.String()
			for m := d.Uint(); m > 0; m-- {
				te := TypeError{Line: int(d.Int()), Col: int(d.Int()), EndLine: int(d.Int()), EndCol: int(d.Int()), Message: d.String()}
				for h := d.Uint(); h > 0; h-- {
					te.Hints = append(te.Hints, d.String())
				}
				te.Code = d.String()
				for a := d.Uint(); a > 0; a-- {
					te.Args = append(te.Args, d.String())
				}
				if file := d.String(); file != "" {
					te.File = filePath(file)
				}
				f.Errors[name] = append(f.Errors[name], te)
			}
		}
		for n := d.Uint(); n > 0; n-- {
			name := d.String()
			for m := d.Uint(); m > 0; m-- {
				r := factRecording{iface: d.String(), typeName: d.String()}
				r.rec.Pos = pos()
				r.rec.Kind = RecordingKind(d.Int())
				if d.Bool() {
					r.rec.Derive = &DeriveCtx{Iface: d.String(), TypeName: d.String(), DerivePos: pos(), FieldName: d.String(), FieldPos: pos(), NoEquality: d.String()}
				}
				r.rec.Op = d.String()
				r.rec.TypeOrigin = d.String()
				r.rec.IfaceOrigin = d.String()
				r.rec.IfaceTypeParams = d.String()
				r.rec.Callee, r.rec.Param = d.String(), d.String()
				r.rec.Arg = int(d.Int())
				r.rec.Tag = d.String()
				r.rec.Bound = ImplBound{Receiver: d.String(), Iface: d.String(), Param: d.String(), Bound: d.String()}
				f.manifests[name] = append(f.manifests[name], r)
			}
		}
		ok = d.Done()
	})
	if err != nil {
		return nil, err
	}
	if !ok {
		return nil, errors.New("analysis: not std facts of this format")
	}
	return f, nil
}
