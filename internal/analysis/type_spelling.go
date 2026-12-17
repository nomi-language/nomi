package analysis

import (
	"encoding/binary"
	"errors"
	"fmt"
)

// A type's spelling: a closed type as bytes that read back, in a process
// that holds the same declarations, as the type. Something built from a
// checked program and kept apart from it (internal/irbuild's std bundle)
// carries a checker type this way.
//
// A spelling is the type's own kind and what only it holds (a built-in's
// name, a declared type's identity, a function type's default count, an
// anonymous struct's field names), then its parts as typeChildren answers
// them, each spelled the same way, and it reads back through
// withTypeChildren (the package doc, "Walks over a type"). A declared type
// is spelled by its identity, its declaring file's origin and its name
// (StructType.Origin), and its arguments; reading it back asks the caller
// for the declaration and instantiates it at the arguments. A solved or
// closed inference variable is spelled as its type. A type parameter, an
// unsolved variable, a generic alias and a function type that carries
// `where` bounds have no spelling: none is the type of a value.

// The kinds a spelling starts with.
const (
	spellNone byte = iota
	spellBuiltin
	spellDeclared
	spellList
	spellMap
	spellTuple
	spellFunc
	spellAnonStruct
	spellConjunction
	spellPartial
)

// AppendTypeSpelling appends t's spelling to dst, or answers why t has
// none.
func AppendTypeSpelling(dst []byte, t Type) ([]byte, error) {
	return appendTypeSpelling(dst, t, 0)
}

// ReadTypeSpelling reads the type src's first spelling names, and answers
// it with the bytes after it. decl answers the declaration a file declares
// by name, the file named by its origin, or nil when there is none.
func ReadTypeSpelling(src []byte, decl func(origin, name string) Type) (Type, []byte, error) {
	r := &spellingReader{b: src, decl: decl}
	t := r.read(0)
	if r.err != nil {
		return nil, nil, r.err
	}
	return t, r.b, nil
}

func appendTypeSpelling(dst []byte, t Type, depth int) ([]byte, error) {
	if depth > maxTypeWalkDepth {
		return nil, errors.New("a type nested past the walk's bound")
	}
	// A declared type's identity.
	declared, origin, name := false, "", ""
	switch tt := t.(type) {
	case nil:
		return append(dst, spellNone), nil
	case *TypeVar:
		if tt.Resolved != nil {
			return appendTypeSpelling(dst, tt.Resolved, depth)
		}
		if tt.Closed != nil {
			return appendTypeSpelling(dst, tt.Closed, depth)
		}
		return nil, fmt.Errorf("an unsolved inference variable %s", tt)
	case *TypeParam_, *AliasTemplate:
		return nil, fmt.Errorf("%s is not the type of a value", t)
	case *PrimitiveType:
		if tt.Origin == "" {
			if primitiveTypes[tt.Name_] != tt {
				return nil, fmt.Errorf("%s is no built-in type", tt.Name_)
			}
			dst = append(dst, spellBuiltin)
			return appendSpellingString(dst, tt.Name_), nil
		}
		declared, origin, name = true, tt.Origin, tt.Name_
	case *StructType:
		declared, origin, name = true, tt.Origin, tt.Name
	case *EnumType:
		declared, origin, name = true, tt.Origin, tt.Name
	case *DistinctType:
		declared, origin, name = true, tt.Origin, tt.Name
	case *InterfaceType:
		if tt.DefaultSelf {
			return nil, fmt.Errorf("%s as a default's self is not the type of a value", tt)
		}
		declared, origin, name = true, tt.Origin, tt.Name
	case *ListType:
		dst = append(dst, spellList)
	case *MapType:
		dst = append(dst, spellMap)
	case *TupleType:
		dst = append(dst, spellTuple)
	case *FuncType:
		if len(tt.WhereBounds) > 0 {
			return nil, fmt.Errorf("%s carries where bounds", tt)
		}
		dst = binary.AppendUvarint(append(dst, spellFunc), uint64(tt.DefaultCount))
	case *AnonStructType:
		dst = binary.AppendUvarint(append(dst, spellAnonStruct), uint64(len(tt.Fields)))
		for _, f := range tt.Fields {
			dst = appendSpellingString(dst, f.Name)
			dst = append(dst, spellingBool(f.HasDefault))
		}
	case *ConjunctionType:
		dst = append(dst, spellConjunction)
	case *PartialType:
		dst = append(dst, spellPartial)
	default:
		return nil, fmt.Errorf("a %T has no spelling", t)
	}
	if declared {
		if origin == "" {
			return nil, fmt.Errorf("%s has no declaring file", t)
		}
		dst = appendSpellingString(appendSpellingString(append(dst, spellDeclared), origin), name)
	}
	kids := typeChildren(t)
	dst = binary.AppendUvarint(dst, uint64(len(kids)))
	for _, k := range kids {
		var err error
		if dst, err = appendTypeSpelling(dst, k, depth+1); err != nil {
			return nil, err
		}
	}
	return dst, nil
}

func appendSpellingString(dst []byte, s string) []byte {
	return append(binary.AppendUvarint(dst, uint64(len(s))), s...)
}

func spellingBool(b bool) byte {
	if b {
		return 1
	}
	return 0
}

// spellingReader reads spellings from b.
type spellingReader struct {
	b    []byte
	decl func(origin, name string) Type
	err  error
}

func (r *spellingReader) fail(format string, args ...any) {
	if r.err == nil {
		r.err = fmt.Errorf("a type's spelling: "+format, args...)
	}
}

func (r *spellingReader) byte1() byte {
	if r.err != nil || len(r.b) == 0 {
		r.fail("ends early")
		return 0
	}
	c := r.b[0]
	r.b = r.b[1:]
	return c
}

func (r *spellingReader) uv() int {
	v, n := binary.Uvarint(r.b)
	if r.err != nil || n <= 0 || v > 1<<20 {
		r.fail("a bad number")
		return 0
	}
	r.b = r.b[n:]
	return int(v)
}

// count is a number of things each spelled in at least one byte.
func (r *spellingReader) count() int {
	n := r.uv()
	if n > len(r.b) {
		r.fail("a count past its end")
		return 0
	}
	return n
}

func (r *spellingReader) str() string {
	n := r.uv()
	if r.err != nil || n > len(r.b) {
		r.fail("a bad string")
		return ""
	}
	s := string(r.b[:n])
	r.b = r.b[n:]
	return s
}

func (r *spellingReader) read(depth int) Type {
	if depth > maxTypeWalkDepth {
		r.fail("nests past the walk's bound")
		return nil
	}
	var shell Type
	declared := false
	switch tag := r.byte1(); tag {
	case spellNone:
		return nil
	case spellBuiltin:
		name := r.str()
		if t, ok := primitiveTypes[name]; ok {
			return t
		}
		r.fail("no built-in type %s", name)
		return nil
	case spellDeclared:
		origin, name := r.str(), r.str()
		if r.err != nil {
			return nil
		}
		if shell = r.decl(origin, name); shell == nil {
			r.fail("%s declares no %s", origin, name)
			return nil
		}
		declared = true
	case spellList:
		shell = &ListType{}
	case spellMap:
		shell = &MapType{}
	case spellTuple:
		shell = &TupleType{}
	case spellFunc:
		shell = &FuncType{DefaultCount: r.uv()}
	case spellAnonStruct:
		fields := make([]FieldDef, r.count())
		for i := range fields {
			fields[i] = FieldDef{Name: r.str(), HasDefault: r.byte1() == 1}
		}
		shell = &AnonStructType{Fields: fields}
	case spellConjunction:
		shell = &ConjunctionType{}
	case spellPartial:
		shell = &PartialType{}
	default:
		r.fail("an unknown kind %d", tag)
		return nil
	}
	kids := make([]Type, r.count())
	for i := range kids {
		kids[i] = r.read(depth + 1)
	}
	if r.err != nil {
		return nil
	}
	if declared {
		if len(kids) == 0 {
			return shell
		}
		// An instance of the declaration, recorded with it as the
		// checker records one (instantiateNominal).
		return instantiateNominal(shell, kids)
	}
	// The shell takes as many parts as were read, where the kind's count
	// is not fixed.
	switch s := shell.(type) {
	case *TupleType:
		s.Elems = make([]Type, len(kids))
	case *FuncType:
		if len(kids) > 0 {
			s.Params = make([]Type, len(kids)-1)
		}
	case *ConjunctionType:
		s.Members = make([]*InterfaceType, len(kids))
	}
	if len(typeChildren(shell)) != len(kids) {
		r.fail("%d parts for a %T", len(kids), shell)
		return nil
	}
	t := withTypeChildren(shell, kids)
	if t == shell {
		// A conjunction of parts that are not all interfaces.
		r.fail("a conjunction of %d parts that are not all interfaces", len(kids))
		return nil
	}
	return t
}
