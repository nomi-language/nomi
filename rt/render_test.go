package rt

import "testing"

// The row and Debug on rt's renderers: the differences internal/ir/render.go
// records, each disagreeing exactly as written, and the leaves they share. A
// Decimal and a Dynamic read in a row as their written `impl Debug` renders
// them, at the top and inside a record, a struct, a tuple, a List and an
// Option, as a String reads as its literal in both. A debugger's variable
// reads as the row does. DisplayText is the row with Display's leaf at the
// top, so a top-level String is raw and a top-level Decimal is its digits.
func TestRender_RowAndDebug(t *testing.T) {
	dec, err := ParseDecimal("1.50")
	if err != nil {
		t.Fatal(err)
	}
	dyn := Dynamic{Inner: "hello"}
	point := NewStructDesc("shapes.Point", []FieldSpec{{"y", SlotInt}, {"x", SlotInt}}).Make(int64(2), int64(1))
	record := AnonDesc([]FieldSpec{{"s", SlotString}, {"d", SlotRef}}).Make(dec, `a"b`)
	price := NewStructDesc("shop.Price", []FieldSpec{{"amount", SlotRef}}).Make(dec)
	option := NewEnumDesc("option.Option", []VariantSpec{
		{Name: "Some", Shape: VariantPositional, Fields: []FieldSpec{{Type: SlotRef}}},
		{Name: "None"},
	})
	handle := HostHandle{TypeName: "shapes.Handle", Value: new(int)}
	id := NewDistinctDesc("ids.Id", ptr(SlotInt)).Make(int64(5))
	idHook := HookFunc(func(v any) (string, bool, error) {
		if r, ok := v.(*Record); ok && r.Desc.Name == "ids.Id" {
			return "#5", true, nil
		}
		return "", false, nil
	})
	both := `(1.50d, "hello")`
	listed := `[1.50d, "hello"]`

	// rowWith is RowTextWith's text, "" when it is the row.
	type want struct{ row, rowWith, display, debug string }
	cases := []struct {
		name string
		v    any
		hook DebugHook
		want want
	}{
		// The differences.
		{"struct", point, nil, want{row: "Point{x: 1, y: 2}", display: "Point{x: 1, y: 2}",
			debug: "Point{y: 2, x: 1}"}},
		{"hand impl", id, idHook, want{row: "Id(5)", rowWith: "#5", display: "Id(5)", debug: "#5"}},
		// The agreements.
		{"host value with no impl", handle, nil, want{row: "Handle", display: "Handle", debug: "Handle"}},
		{"host value nested", TupleDesc(SlotRef, SlotInt).Make(handle, int64(1)), nil,
			want{row: "(Handle, 1)", display: "(Handle, 1)", debug: "(Handle, 1)"}},
		{"Decimal", dec, nil, want{row: "1.50d", display: "1.50", debug: "1.50d"}},
		{"Dynamic", dyn, nil, want{row: `"hello"`, display: `"hello"`, debug: `"hello"`}},
		{"String", `f"\.txt`, nil, want{row: `"f\"\\.txt"`, display: `f"\.txt`, debug: `"f\"\\.txt"`}},
		{"record", record, nil, want{row: `{d: 1.50d, s: "a\"b"}`, display: `{d: 1.50d, s: "a\"b"}`,
			debug: `{d: 1.50d, s: "a\"b"}`}},
		{"struct field", price, nil, want{row: "Price{amount: 1.50d}", display: "Price{amount: 1.50d}",
			debug: "Price{amount: 1.50d}"}},
		{"tuple", TupleDesc(SlotRef, SlotRef).Make(dec, dyn), nil, want{row: both, display: both, debug: both}},
		{"List", ConsCell[any, List[any]](dec, ConsCell[any, List[any]](dyn, nil)), nil,
			want{row: listed, display: listed, debug: listed}},
		{"Option", option.MakeVariant(0, dec), nil, want{row: "Some(1.50d)", display: "Some(1.50d)",
			debug: "Some(1.50d)"}},
	}
	for _, c := range cases {
		if got := RowText(c.v); got != c.want.row {
			t.Errorf("%s: Row %q, want %q", c.name, got, c.want.row)
		}
		rowWith := c.want.rowWith
		if rowWith == "" {
			rowWith = c.want.row
		}
		if got, err := RowTextWith(c.v, c.hook); err != nil || got != rowWith {
			t.Errorf("%s: RowTextWith %q, %v; want %q", c.name, got, err, rowWith)
		}
		if got := DisplayText(c.v); got != c.want.display {
			t.Errorf("%s: DisplayText %q, want %q", c.name, got, c.want.display)
		}
		if got, err := DebugText(c.v, c.hook); err != nil || got != c.want.debug {
			t.Errorf("%s: Debug %q, %v; want %q", c.name, got, err, c.want.debug)
		}
		if got := Inspect(c.v).Text(); got != c.want.row {
			t.Errorf("%s: a debugger's variable %q, want %q", c.name, got, c.want.row)
		}
	}
}

func ptr[T any](v T) *T { return &v }

// A host handle's Debug is the impl the hook owns for its TypeName, at the top
// and nested; with no impl it is the bare type name, which is what the front
// end's synthesized host-type Debug renders.
func TestRender_HostHandleDebug(t *testing.T) {
	re := HostHandle{TypeName: "regex.Regex", Value: new(int)}
	handle := HostHandle{TypeName: "shapes.Handle", Value: new(int)}
	hook := HookFunc(func(v any) (string, bool, error) {
		if h, ok := v.(HostHandle); ok && h.TypeName == "regex.Regex" {
			return "Regex`a+`", true, nil
		}
		return "", false, nil
	})
	list := ConsCell[any, List[any]](re, ConsCell[any, List[any]](handle, nil))
	for _, c := range []struct {
		v    any
		hook DebugHook
		want string
	}{
		{re, hook, "Regex`a+`"},
		{re, nil, "Regex"},
		{handle, nil, "Handle"},
		{list, hook, "[Regex`a+`, Handle]"},
	} {
		got, err := DebugText(c.v, c.hook)
		if err != nil || got != c.want {
			t.Errorf("DebugText %q, %v; want %q", got, err, c.want)
		}
	}
}

// RowTextWith renders a value the hook owns through the hook at every depth,
// and everything else exactly as RowText does: nested Strings quoted, fields
// sorted.
func TestRender_RowTextWithHonorsTheHookAtEveryDepth(t *testing.T) {
	id := NewDistinctDesc("ids.Id", ptr(SlotInt)).Make(int64(5))
	hook := HookFunc(func(v any) (string, bool, error) {
		if r, ok := v.(*Record); ok && r.Desc.Name == "ids.Id" {
			return "#5", true, nil
		}
		return "", false, nil
	})
	point := NewStructDesc("shapes.Point", []FieldSpec{{"y", SlotRef}, {"x", SlotString}}).Make(id, "a")
	list := ConsCell[any, List[any]](id, ConsCell[any, List[any]](point, nil))
	for _, c := range []struct {
		v    any
		want string
	}{
		{id, "#5"},
		{point, `Point{x: "a", y: #5}`},
		{list, `[#5, Point{x: "a", y: #5}]`},
		{"s", `"s"`},
	} {
		got, err := RowTextWith(c.v, hook)
		if err != nil || got != c.want {
			t.Errorf("RowTextWith %q, %v; want %q", got, err, c.want)
		}
		if plain, _ := RowTextWith(c.v, nil); plain != RowText(c.v) {
			t.Errorf("RowTextWith(nil) %q, RowText %q", plain, RowText(c.v))
		}
	}
}

// A lazy Iter renders as `<iter>` in every rendering, nested or not, and
// rendering it does not run it.
func TestRender_AnIterIsAPlaceholderAndIsNotRun(t *testing.T) {
	ran := 0
	var seq Seq[any]
	seq.Run = func(fr *Frame, yield func(*Frame, any) bool) bool {
		ran++
		return yield(fr, int64(1))
	}
	if got := RowText(seq); got != "<iter>" {
		t.Errorf("row %s", got)
	}
	if got, err := DebugText(seq, nil); err != nil || got != "<iter>" {
		t.Errorf("debug %s %v", got, err)
	}
	list := ConsCell[any, List[any]](seq, nil)
	if got := RowText(list); got != "[<iter>]" {
		t.Errorf("list row %s", got)
	}
	if got, err := DebugText(list, nil); err != nil || got != "[<iter>]" {
		t.Errorf("list debug %s %v", got, err)
	}
	tuple := TupleDesc(SlotRef, SlotInt).Make(seq, int64(1))
	if got := RowText(tuple); got != "(<iter>, 1)" {
		t.Errorf("tuple row %s", got)
	}
	if got, err := DebugText(tuple, nil); err != nil || got != "(<iter>, 1)" {
		t.Errorf("tuple debug %s %v", got, err)
	}
	if ran != 0 {
		t.Errorf("rendering ran the sequence %d times", ran)
	}
}

// A view of a source renders as the source and answers the source's
// known_count; a pipeline's sequence declines both.
func TestRender_AViewIsItsSource(t *testing.T) {
	src := ConsCell[any, List[any]](int64(1), ConsCell[any, List[any]](int64(2), nil))
	view := ListCellSeq[any](src)
	view.Src = src
	view.Count = func(*Frame) Option[int64] { return ListCellKnownCount[any](src) }
	if got := RowText(view); got != "[1, 2]" {
		t.Errorf("row %s", got)
	}
	if got, err := DebugText(view, nil); err != nil || got != "[1, 2]" {
		t.Errorf("debug %s %v", got, err)
	}
	if got := SeqKnownCount(nil, view); got.Tag != TagSome || got.Some != 2 {
		t.Errorf("known_count of the view %+v", got)
	}
	mapped := SeqMap(view, func(_ *Frame, x any) any { return x })
	if got := SeqKnownCount(nil, mapped); got.Tag != TagNone {
		t.Errorf("known_count of a pipeline %+v", got)
	}
	if got, err := DebugText(mapped, nil); err != nil || got != "<iter>" {
		t.Errorf("pipeline debug %s %v", got, err)
	}
}

func TestRender_PreludeEnumsCollectionsAndSets(t *testing.T) {
	option := NewEnumDesc("option.Option", []VariantSpec{
		{Name: "Some", Shape: VariantPositional, Fields: []FieldSpec{{Type: SlotRef}}},
		{Name: "None"},
	})
	list := ConsCell[any, List[any]](option.MakeVariant(0, "x"), ConsCell[any, List[any]](option.NewVariant(1), nil))
	if got := RowText(list); got != `[Some("x"), None]` {
		t.Errorf("row %s", got)
	}
	if got, err := DebugText(list, nil); err != nil || got != `[Some("x"), None]` {
		t.Errorf("debug %s %v", got, err)
	}
	items := MapOf(Hash, Equal, []MapEntry[any, any]{{Key: int64(2), Val: true}, {Key: int64(1), Val: true}})
	set := NewStructDesc("sets.Set", []FieldSpec{{"items", SlotRef}}).Make(items)
	if got := RowText(set); got != "Set[2, 1]" {
		t.Errorf("set row %s", got)
	}
	if got, err := DebugText(set, nil); err != nil || got != "Set[2, 1]" {
		t.Errorf("set debug %s %v", got, err)
	}
	// Nested, and with String members, which the row writes as literals.
	strs := NewStructDesc("sets.Set", []FieldSpec{{"items", SlotRef}}).Make(
		MapOf(Hash, Equal, []MapEntry[any, any]{{Key: `a"b`, Val: true}}))
	holder := NewStructDesc("m.Holder", []FieldSpec{{"s", SlotRef}}).Make(strs)
	if got := RowText(holder); got != `Holder{s: Set["a\"b"]}` {
		t.Errorf("nested set row %s", got)
	}
	if got := RowText(ConsCell[any, List[any]](set, nil)); got != "[Set[2, 1]]" {
		t.Errorf("set in list row %s", got)
	}
	tuple := TupleDesc(SlotInt, SlotString, SlotRef).Make(int64(1), `\`, Unit{})
	if RowText(tuple) != `(1, "\\", Unit)` {
		t.Errorf("tuple row %s", RowText(tuple))
	}
	if got, _ := DebugText(tuple, nil); got != `(1, "\\", Unit)` {
		t.Errorf("tuple debug %s", got)
	}
	if got := RowText(Map[any, any]{}); got != "{}" {
		t.Errorf("empty map %s", got)
	}
}

// A Set's members render through the same hook as a List's: a user enum
// member whose impl the hook owns renders through it.
func TestRender_SetMembersRenderThroughTheHook(t *testing.T) {
	color := NewEnumDesc("shapes.Color", []VariantSpec{{Name: "Red"}, {Name: "Blue"}})
	items := MapOf(Hash, Equal, []MapEntry[any, any]{{Key: color.NewVariant(0), Val: true}})
	set := NewStructDesc("sets.Set", []FieldSpec{{"items", SlotRef}}).Make(items)
	hook := HookFunc(func(v any) (string, bool, error) {
		if r, ok := v.(*Record); ok && r.Desc == color {
			return "<" + r.Variant().Name + ">", true, nil
		}
		return "", false, nil
	})
	if got, err := DebugText(set, hook); err != nil || got != "Set[<Red>]" {
		t.Errorf("set debug %q %v", got, err)
	}
}

// A declared type with no impl the hook owns renders as the literal that
// builds it (the spec's universal Debug): a struct's fields in declaration
// order, a variant by its shape, an `embeds` variant as the value it holds,
// and a payload or inner value written as a tuple of its parts as those
// parts, where one of a tuple type keeps its parentheses. A nested part
// whose type the hook owns renders through the hook.
func TestRender_DeclaredTypesRenderAsTheirLiterals(t *testing.T) {
	pair := TupleDesc(SlotInt, SlotString).Make(int64(1), "x")
	point := NewStructDesc("shapes.Point", []FieldSpec{{"y", SlotInt}, {"x", SlotInt}}).Make(int64(2), int64(1))
	empty := NewStructDesc("shapes.Empty", nil).Make()
	shape := NewEnumDesc("shapes.Shape", []VariantSpec{
		{Name: "Dot", Shape: VariantBare},
		{Name: "Circle", Shape: VariantPositional, Fields: []FieldSpec{{Type: SlotFloat}}},
		{Name: "Duo", Shape: VariantPositional, Fields: []FieldSpec{{Type: SlotRef}}, Spread: true},
		{Name: "Held", Shape: VariantPositional, Fields: []FieldSpec{{Type: SlotRef}}},
		{Name: "Rect", Shape: VariantFields, Fields: []FieldSpec{{"w", SlotInt}, {"h", SlotInt}}},
		{Name: "Point", Shape: VariantEmbedded, Fields: []FieldSpec{{Type: SlotRef}}},
	})
	coord := NewDistinctDesc("shapes.Coord", ptr(SlotRef))
	coord.Spread = true
	wrapped := NewDistinctDesc("shapes.Wrapped", ptr(SlotRef))
	shown := NewStructDesc("shapes.Shown", []FieldSpec{{"v", SlotInt}}).Make(int64(7))
	holder := NewStructDesc("shapes.Holder", []FieldSpec{{"s", SlotRef}, {"p", SlotRef}}).Make(shown, point)
	hook := HookFunc(func(v any) (string, bool, error) {
		if r, ok := v.(*Record); ok && r.Desc.Name == "shapes.Shown" {
			return "must Shown", true, nil
		}
		return "", false, nil
	})
	for _, c := range []struct {
		name string
		v    any
		want string
	}{
		{"struct", point, "Point{y: 2, x: 1}"},
		{"empty struct", empty, "Empty{}"},
		{"bare variant", shape.NewVariant(0), "Dot"},
		{"positional variant", shape.MakeVariant(1, 1.5), "Circle(1.5)"},
		{"spread variant", shape.MakeVariant(2, pair), `Duo(1, "x")`},
		{"variant holding a tuple", shape.MakeVariant(3, pair), `Held((1, "x"))`},
		{"struct-shaped variant", shape.MakeVariant(4, int64(3), int64(4)), "Rect{w: 3, h: 4}"},
		{"embedded variant", shape.MakeVariant(5, point), "Point{y: 2, x: 1}"},
		{"spread distinct", coord.Make(pair), `Coord(1, "x")`},
		{"distinct holding a tuple", wrapped.Make(pair), `Wrapped((1, "x"))`},
		{"a hooked part", holder, "Holder{s: must Shown, p: Point{y: 2, x: 1}}"},
	} {
		got, err := DebugText(c.v, hook)
		if err != nil || got != c.want {
			t.Errorf("%s: Debug %q, %v; want %q", c.name, got, err, c.want)
		}
	}
}

// Every rendering of a declared type writes a payload or an inner value
// declared as a tuple of its parts as those parts, as the literal that
// builds it does, and one of a tuple type with its parentheses: the
// assertion row (with and without a hook), the structural Display, the
// structural Debug and a debugger's one-line text, at the top and nested
// in a List.
func TestRender_EveryRendererWritesAPayloadOfPartsAsWritten(t *testing.T) {
	pair := TupleDesc(SlotInt, SlotString).Make(int64(1), "x")
	shape := NewEnumDesc("shapes.Shape", []VariantSpec{
		{Name: "Duo", Shape: VariantPositional, Fields: []FieldSpec{{Type: SlotRef}}, Spread: true},
		{Name: "Held", Shape: VariantPositional, Fields: []FieldSpec{{Type: SlotRef}}},
	})
	coord := NewDistinctDesc("shapes.Coord", ptr(SlotRef))
	coord.Spread = true
	wrapped := NewDistinctDesc("shapes.Wrapped", ptr(SlotRef))
	noHook := HookFunc(func(any) (string, bool, error) { return "", false, nil })
	renderers := []struct {
		name   string
		render func(any) (string, error)
	}{
		{"RowText", func(v any) (string, error) { return RowText(v), nil }},
		{"RowTextWith", func(v any) (string, error) { return RowTextWith(v, noHook) }},
		{"DisplayText", func(v any) (string, error) { return DisplayText(v), nil }},
		{"DisplayTextWith", func(v any) (string, error) { return DisplayTextWith(v, RowText), nil }},
		{"DebugText", func(v any) (string, error) { return DebugText(v, nil) }},
		{"DebugText with a hook", func(v any) (string, error) { return DebugText(v, noHook) }},
		{"Inspect", func(v any) (string, error) { return Inspect(v).Text(), nil }},
	}
	cases := []struct {
		name string
		v    any
		want string
	}{
		{"variant of parts", shape.MakeVariant(0, pair), `Duo(1, "x")`},
		{"variant of a tuple", shape.MakeVariant(1, pair), `Held((1, "x"))`},
		{"distinct of parts", coord.Make(pair), `Coord(1, "x")`},
		{"distinct of a tuple", wrapped.Make(pair), `Wrapped((1, "x"))`},
	}
	n := 0
	for _, r := range renderers {
		for _, c := range cases {
			for _, nested := range []bool{false, true} {
				v, want := c.v, c.want
				if nested {
					v, want = Cons[any](c.v, nil), "["+c.want+"]"
				}
				got, err := r.render(v)
				if err != nil || got != want {
					t.Errorf("%s of a %s (nested %v): %q, %v; want %q", r.name, c.name, nested, got, err, want)
				}
				n++
			}
		}
	}
	if n != len(renderers)*len(cases)*2 {
		t.Fatalf("checked %d renderings, want %d", n, len(renderers)*len(cases)*2)
	}
}

// A positional variant's Debug is the call that builds it when its payload
// is a struct the variant shares its name with, `Click(Click{x: 1})`, as
// the derived Debug writes it (spec §12 *Derive*), and a struct-payload
// variant is its fields.
func TestDebugText_APositionalVariantOfASameNamedStructIsACall(t *testing.T) {
	click := NewStructDesc("ui.Click", []FieldSpec{{"x", SlotInt}})
	event := NewEnumDesc("ui.Event", []VariantSpec{
		{Name: "Click", Shape: VariantPositional, Fields: []FieldSpec{{Type: SlotRef}}},
		{Name: "Rect", Shape: VariantFields, Fields: []FieldSpec{{"w", SlotInt}}},
	})
	for _, c := range []struct {
		v    any
		want string
	}{
		{event.MakeVariant(0, click.Make(int64(1))), "Click(Click{x: 1})"},
		{event.MakeVariant(1, int64(2)), "Rect{w: 2}"},
	} {
		if got, err := DebugText(c.v, nil); err != nil || got != c.want {
			t.Errorf("Debug %q, %v; want %q", got, err, c.want)
		}
	}
}
