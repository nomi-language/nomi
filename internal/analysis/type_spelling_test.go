package analysis

import (
	"strings"
	"testing"
)

// TestTypeSpelling_ReadsBackAsTheType spells a type of every kind that has
// a spelling, declared types among them by their identity, and requires
// each to read back as an equal type, with nothing left over, through a
// lookup that answers the declarations. A closed inference variable reads
// back as its closed type.
func TestTypeSpelling_ReadsBackAsTheType(t *testing.T) {
	tp := &TypeParam_{Name_: "T"}
	pair := &StructType{Origin: "lib/pairs", Name: "Pair", TypeParams: []string{"T"}, TypeParamDefs: []*TypeParam_{tp},
		Fields: []FieldDef{{Name: "first", Type: tp}}}
	shape := &InterfaceType{Origin: "lib/shapes", Name: "Shape"}
	named := &InterfaceType{Origin: "lib/shapes", Name: "Named"}
	handle := &PrimitiveType{Origin: "lib/host", Name_: "Handle"}
	decls := map[string]Type{"lib/pairs.Pair": pair, "lib/shapes.Shape": shape, "lib/shapes.Named": named, "lib/host.Handle": handle}
	lookup := func(origin, name string) Type { return decls[origin+"."+name] }
	pairOf := func(arg Type) Type { return instantiateNominal(pair, []Type{arg}) }
	types := []Type{
		TypeInt,
		handle,
		shape,
		pairOf(TypeString),
		&ListType{Elem: pairOf(&MapType{Key: TypeString, Val: TypeUnit})},
		&TupleType{Elems: []Type{TypeInt, shape, &TupleType{}}},
		&FuncType{Params: []Type{TypeInt, TypeString}, Return: TypeBytes, DefaultCount: 1},
		&FuncType{Params: []Type{TypeInt}},
		&AnonStructType{Fields: []FieldDef{{Name: "a", Type: TypeInt}, {Name: "b", Type: pairOf(TypeFloat)}}},
		NewConjunction([]*InterfaceType{shape, named}),
		&PartialType{Inner: pairOf(TypeInt)},
		&ListType{Elem: &TypeVar{ID: 3, Resolved: TypeDecimal}},
		&TypeVar{ID: 4, Closed: TypeUnit},
	}
	for _, ty := range types {
		data, err := AppendTypeSpelling(nil, ty)
		if err != nil {
			t.Errorf("%s has no spelling: %v", ty, err)
			continue
		}
		back, rest, err := ReadTypeSpelling(append(data, 7), lookup)
		if err != nil {
			t.Errorf("%s's spelling does not read back: %v", ty, err)
			continue
		}
		if !sameSpelledType(back, ty) {
			t.Errorf("%s read back as %s", ty, back)
		}
		if len(rest) != 1 || rest[0] != 7 {
			t.Errorf("%s's spelling left %v after it, not the byte that followed", ty, rest)
		}
	}
	back, _, err := ReadTypeSpelling(mustSpell(t, pairOf(TypeInt)), lookup)
	if err != nil {
		t.Fatal(err)
	}
	if st, ok := back.(*StructType); !ok || st == pair || len(st.TypeArgs) != 1 || st.Fields[0].Type != tp {
		t.Errorf("Pair<Int> read back as %#v, not an instance of the declaration", back)
	}
}

// TestTypeSpelling_RefusesWhatIsNotTheTypeOfAValue requires the types no
// value has, and a declaration the reader cannot find, to be refused with
// their reason.
func TestTypeSpelling_RefusesWhatIsNotTheTypeOfAValue(t *testing.T) {
	refused := map[string]Type{
		"is not the type of a value":     &ListType{Elem: &TypeParam_{Name_: "T"}},
		"unsolved inference variable":    &TypeVar{ID: 9},
		"carries where bounds":           &FuncType{Return: TypeInt, WhereBounds: []WhereBound{{Param: &TypeParam_{Name_: "T"}}}},
		"has no declaring file":          &StructType{Name: "Loose"},
		"as a default's self is not the": &InterfaceType{Origin: "lib/shapes", Name: "Shape", DefaultSelf: true},
	}
	for want, ty := range refused {
		if _, err := AppendTypeSpelling(nil, ty); err == nil || !strings.Contains(err.Error(), want) {
			t.Errorf("spelling %s answered %v, want an error saying %q", ty, err, want)
		}
	}
	data := mustSpell(t, &StructType{Origin: "lib/gone", Name: "Gone"})
	if _, _, err := ReadTypeSpelling(data, func(string, string) Type { return nil }); err == nil || !strings.Contains(err.Error(), "lib/gone declares no Gone") {
		t.Errorf("reading a declaration nothing answers gave %v", err)
	}
	if _, _, err := ReadTypeSpelling(data[:len(data)-2], func(string, string) Type { return TypeInt }); err == nil {
		t.Errorf("a cut spelling read back")
	}
}

// sameSpelledType reports whether back is what spelling want reads back
// as: an equal type, a Partial of an equal one (TypesEqual compares no
// Partial), or a closed variable's type.
func sameSpelledType(back, want Type) bool {
	if v, ok := want.(*TypeVar); ok && v.Resolved == nil {
		want = v.Closed
	}
	if bp, ok := back.(*PartialType); ok {
		wp, ok := want.(*PartialType)
		return ok && TypesEqual(bp.Inner, wp.Inner)
	}
	return TypesEqual(back, want) && back.String() == want.String()
}

func mustSpell(t *testing.T, ty Type) []byte {
	t.Helper()
	data, err := AppendTypeSpelling(nil, ty)
	if err != nil {
		t.Fatal(err)
	}
	return data
}
