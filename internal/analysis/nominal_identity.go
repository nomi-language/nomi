package analysis

import (
	"strconv"
	"strings"
)

// Nominal type identity.
//
// A struct, enum, distinct type, interface, or non-generic host type is
// identified by the pair (Origin, Name) — never by Name alone. Origin is the
// declaring file's build key, the same key BuildProject files itself by:
//
//	"main"          the project entry file, by its module key
//	OriginEntry     a project entry file the build has no key for
//	"std/calendar"  a stdlib file
//	"shapes"        a sibling file in the entry's module
//	"stringkit/pad" a file in a cross-module dependency
//
// Keys are unique per build, so identity needs no disambiguation pass. A
// struct, enum or distinct type declared inside a body has its
// declaration's body origin (BodyOrigin), which names the file and the
// position, so it is neither a module-level type of its name nor another
// body's.
//
// Origin is a separate field rather than a prefix on Name. Prefixing
// forces every comparison to strip the prefix back off. Keeping Name
// short means every display, hover, and diagnostic consumer reads it
// unchanged.

// OriginEntry is the Origin of types declared in a project entry file whose
// module key the build was not given (BuildProject, an in-memory REPL
// input). An entry with a key (BuildProjectFromEntryWithManifest's
// entryModRel) has that key as its Origin, as every other file does. The
// empty string is reserved for OriginUnresolved, so a keyless entry gets an
// explicit token instead. The
// angle brackets cannot collide with a real key: import path segments
// are restricted to [_A-Za-z][_A-Za-z0-9]* (parser.isImportPathSegment).
const OriginEntry = "<entry>"

// BodyOrigin is the Origin of a struct, enum or distinct type declared at
// line:col inside a body of the file whose origin is file. No impl can
// name such a type and no derive can be written for it, so the impl
// identity index never supplies an interface under its origin: a demand
// on it is met structurally or not at all, never by a module-level or std
// type of its name (missing_impl_identity.go). The `#` keeps it apart
// from every build key, whose segments are identifiers.
func BodyOrigin(file string, line, col int) string {
	return file + "#" + strconv.Itoa(line) + ":" + strconv.Itoa(col)
}

// bodyOriginFile is the origin of the file whose body declares the type
// of origin, and whether origin is a body origin (BodyOrigin).
func bodyOriginFile(origin string) (string, bool) {
	i := strings.LastIndexByte(origin, '#')
	if i < 0 {
		return origin, false
	}
	return origin[:i], true
}

// IsBodyOrigin reports whether origin is a body origin (BodyOrigin).
func IsBodyOrigin(origin string) bool {
	_, body := bodyOriginFile(origin)
	return body
}

// OriginUnresolved is the Origin of a type value that did not come from
// a declaration — a shape placeholder the checker fabricates for a
// stdlib type when the real declaration is not loaded (single-file
// analysis with no stdlib). It is the bottom of the identity lattice:
// it matches any origin with the same name, because in a build where no
// real declaration was available there is nothing for it to be confused
// with. Declarations never carry it.
const OriginUnresolved = ""

// sameNominalIdentity reports whether two nominal type names refer to
// the same declaration. Names must match; origins must match unless
// either side is unresolved.
func sameNominalIdentity(originA, nameA, originB, nameB string) bool {
	if nameA != nameB {
		return false
	}
	if originA == OriginUnresolved || originB == OriginUnresolved {
		return true
	}
	return originA == originB
}

// originForKey maps a build file key to the Origin stamped on the types
// that file declares.
func originForKey(key string) string {
	if key == "" {
		return OriginEntry
	}
	return key
}

// originForStandalonePath is the Origin for the single-file analysis
// paths (`BuildFileWithStdlibAtPath`), which have no build key — the LSP
// analyzing an open document, and the runtime analyzing one module file.
//
// A stdlib file must resolve to its real key even when it is the file
// under analysis. Opening std/calendar.nomi in the editor analyzes it as
// the document AND loads it as an import of itself; if the document's
// declarations carried OriginEntry, its own `Date` would not be the
// `Date` its imports resolve to, and every signature in the file would
// report `expected Date, got Date`.
//
// Stdlib-ness, and which module the file is, is stdlibModuleForPath's question
// — the same one DocumentManager.isStdlibFile and isStdlibRecording ask.
func originForStandalonePath(filePath string) string {
	name, ok := stdlibModuleForPath(filePath)
	if !ok {
		return OriginEntry
	}
	return "std/" + name
}

// nominalOrigin reports a type's declaring-module key, and whether the type is
// nominal at all. An interface is included: an existential parameter position
// takes one, and two same-named interfaces are two interfaces. A non-generic
// host type is nominal; a built-in primitive singleton is not.
func nominalOrigin(t Type) (string, bool) {
	switch v := t.(type) {
	case *PrimitiveType:
		if v.Origin != "" {
			return v.Origin, true
		}
	case *StructType:
		return v.Origin, true
	case *EnumType:
		return v.Origin, true
	case *DistinctType:
		return v.Origin, true
	case *InterfaceType:
		return v.Origin, true
	}
	return "", false
}

// The std types a checker rule recognizes a checked type as (isStdType),
// with stdSetType.
var (
	stdResultType    = StdType{Module: "std/results", Name: "Result"}
	stdOptionType    = StdType{Module: "std/option", Name: "Option"}
	stdBoolType      = StdType{Module: "std/bool", Name: "Bool"}
	stdRangeType     = StdType{Module: "std/ranges", Name: "Range"}
	stdVectorType    = StdType{Module: "std/vectors", Name: "Vector"}
	stdIterType      = StdType{Module: "std/iter", Name: "Iter"}
	stdDistinctType  = StdType{Module: "std/structs", Name: "Distinct"}
	stdStructType    = StdType{Module: "std/structs", Name: "Struct"}
	stdToJsonType    = StdType{Module: "std/json", Name: "ToJson"}
	stdFromJsonType  = StdType{Module: "std/json", Name: "FromJson"}
	stdLocalizeType  = StdType{Module: "std/localize", Name: "Localize"}
	stdFragmentType  = StdType{Module: "std/literals", Name: "Fragment"}
	stdDebugType     = StdType{Module: "std/debug", Name: "Debug"}
	stdTaskType      = StdType{Module: "std/tasks", Name: "Task"}
	stdTaskScopeType = StdType{Module: "std/concurrency", Name: "ConcurrentScope"}
	stdStartupType   = StdType{Module: "std/startup", Name: "Startup"}
)

// StdRuleTypes is every std type a checker rule or hint reads a checked
// type or a call's qualifier as (isStdType's types, rangeOwners,
// nonEmptyCounts, stdRouteType, stdSetType), for the test that holds each
// to a type std declares.
func StdRuleTypes() []StdType {
	out := []StdType{
		stdResultType, stdOptionType, stdBoolType, stdRangeType, stdVectorType,
		stdIterType, stdDistinctType, stdStructType, stdToJsonType, stdFromJsonType,
		stdLocalizeType, stdFragmentType, stdDebugType, stdRouteType, stdSetType,
		stdTaskType, stdTaskScopeType,
	}
	for t := range rangeOwners {
		out = append(out, t)
	}
	for t := range nonEmptyCounts {
		out = append(out, t)
	}
	return out
}

// isStdType reports whether t is s, a type or interface std declares, by
// its nominal identity (sameNominalIdentity): a type of the declaration's
// origin and name, or a placeholder of the name the checker fabricates in
// a build without the declaration (OriginUnresolved). A
// program's type of the same name is not, and neither is a type variable:
// the caller resolves t. It is the one question "is this std's X" a rule
// asks of a checked type; StdRuleTypes lists every s a rule asks it with.
func isStdType(t Type, s StdType) bool {
	switch t := t.(type) {
	case *EnumType:
		return t != nil && sameNominalIdentity(t.Origin, t.Name, s.Module, s.Name)
	case *StructType:
		return t != nil && sameNominalIdentity(t.Origin, t.Name, s.Module, s.Name)
	case *DistinctType:
		return t != nil && sameNominalIdentity(t.Origin, t.Name, s.Module, s.Name)
	case *InterfaceType:
		return t != nil && sameNominalIdentity(t.Origin, t.Name, s.Module, s.Name)
	case *PrimitiveType:
		return t != nil && sameNominalIdentity(t.Origin, t.Name_, s.Module, s.Name)
	}
	return false
}
