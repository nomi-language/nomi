package main

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/std"
	"github.com/nomi-language/nomi/vmhost"
)

// unansweredWritten are the public std functions written in Nomi that the
// effects walk has no answer for (Program.StdEffects), so the reference
// gives them no "Has effects" line whether or not they have one, and they
// read as pure. Each is a function of a module lowered with each program
// (programStdModules) that its tests do not instantiate, or a generic
// function whose instance at Infallible declines and whose module's tests
// do not instantiate it either: its body needs an impl Infallible has none
// of, or the builder lowers its calls to something other than its body
// (`Set.insert` is a machine operation, `Iter.map` builds the pipeline
// itself). The list only shrinks.
var unansweredWritten = []string{
	// Modules lowered with each program, which its tests do not instantiate.
	"std::actors Actor.start",
	"std::actors Actor.cast",
	"std::actors Actor.call",
	"std::actors Actor.stop",
	"std::actors Reply.send",
	"std::sessions Session.add_flash",
	"std::sessions Session.renew",
	"std::sql Conn.release",
	// Iter's stages, whose calls build the pipeline.
	"std::iter Iter.with_index",
	"std::iter Iter.take",
	"std::iter Iter.cycle",
	"std::iter Iter.zip",
	"std::iter Iter.take_while",
	"std::iter Iter.map",
	"std::iter Iter.filter",
	"std::iter Iter.drop",
	"std::iter Iter.drop_while",
	"std::iter Iter.flat_map",
	"std::iter Iter.chunks",
	"std::iter Iter.chunk_by",
	"std::iter Iter.from",
	// A body that needs an impl Infallible has none of.
	"std::json decode_field",
	"std::json decode_defaulted_field",
	"std::lists List.equal",
	"std::maps Map.equal",
	"std::sets Set.equal",
	"std::vectors Vector.equal",
	"std::ranges Range.each_while",
	"std::maps Map.keys",
	"std::maps Map.values",
	// Set's machine operations.
	"std::sets Set.insert",
	"std::sets Set.remove",
	"std::sets Set.size",
	"std::sets Set.union",
	"std::sets Set.contains",
	"std::sets Set.each_while",
}

// unansweredDerived are the derived bodies the walk has no answer for: a
// derive of a type no lowering the walk reads holds the body of. The list
// only shrinks.
var unansweredDerived = []string{
	"std::actors Actor.inspect",
	"std::actors Reply.inspect",
	"std::json Json.Case.inspect",
	"std::json ToJson.Options.inspect",
	"std::json FromJson.Options.inspect",
	"std::json Json.Case.to_string",
	"std::json Json.Case.equal",
	"std::json ToJson.Options.equal",
	"std::json FromJson.Options.equal",
	"std::testing Clock.inspect",
}

// Every public std function the reference documents is answered by the
// walk the reference's "Has effects" lines come from, but for the ones the
// two lists above name, so a new function the walk cannot see, a generic
// one whose instance at Infallible declines above all, fails here rather
// than reading as pure, and a listed one the walk comes to answer fails
// until it leaves the list.
func TestReferenceEffectsAnswerEveryFunction(t *testing.T) {
	lib := std.Load()
	var written, derived []string
	at := map[string]int{}
	for _, name := range referenceCandidates(lib) {
		entries := sortedAPIEntries(lib.Files[name], lib.Nodes[name])
		if len(entries) == 0 {
			continue
		}
		program := stdProgramOf(name)
		program.load()
		for _, e := range entries {
			s := e.Sym
			if s.Kind != analysis.SymbolFunction || program.answered[vmhost.DeclAt{Line: s.Pos.Line, Col: s.Pos.Col}] {
				continue
			}
			qualified := s.Name
			if s.OwningType != "" {
				qualified = s.OwningType + "." + s.Name
			}
			key := fmt.Sprintf("std::%s %s", stdImportPath(name), qualified)
			at[key] = s.Pos.Line
			if analysis.IsSynthesizedLine(s.Pos.Line) {
				derived = append(derived, key)
			} else {
				written = append(written, key)
			}
		}
	}
	t.Logf("%d written and %d derived public std functions the walk has no answer for", len(written), len(derived))
	for _, c := range []struct {
		what   string
		found  []string
		listed []string
		fix    string
	}{
		{"written", written, unansweredWritten, "give the function a `//!` example that calls it, so its module's tests lower the body the walk reads"},
		{"derived", derived, unansweredDerived, "a test of the module that uses the derived body at some type lowers it"},
	} {
		for _, f := range c.found {
			if !slices.Contains(c.listed, f) {
				where := ""
				if line := at[f]; !analysis.IsSynthesizedLine(line) {
					where = fmt.Sprintf(" at line %d", line)
				}
				t.Errorf("%s%s has no effects answer and is not in unanswered%s; %s",
					f, where, strings.ToUpper(c.what[:1])+c.what[1:], c.fix)
			}
		}
		for _, l := range c.listed {
			if !slices.Contains(c.found, l) {
				t.Errorf("%s is in unanswered%s, but the walk answers it now: take it out of the list", l, strings.ToUpper(c.what[:1])+c.what[1:])
			}
		}
	}
}
