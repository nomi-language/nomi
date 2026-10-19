package rt

import "testing"

func boxedListFixture() (*List[any], *Record) {
	l := Cons[any](int64(1), Cons[any](int64(2), nil))
	return l, Box(BoxDesc("List<Int>"), l)
}

// A box is its value to every kernel but dispatch: it compares and hashes
// as the value it holds, against a plain value or another box, and every
// rendering and the debugger's tree show the value.
func TestBox_IsItsValueEverywhereButDispatch(t *testing.T) {
	l, b := boxedListFixture()
	other := Box(BoxDesc("List<Int>"), Cons[any](int64(1), Cons[any](int64(2), nil)))
	if !Equal(b, l) || !Equal(l, b) || !Equal(b, other) {
		t.Fatal("a box is not equal to its value")
	}
	if Equal(b, Box(BoxDesc("List<Int>"), Cons[any](int64(3), nil))) {
		t.Fatal("boxes of unequal values compare equal")
	}
	if Hash(b) != Hash(l) || Hash(b) != Hash(other) {
		t.Fatal("a box hashes apart from its value")
	}
	for name, got := range map[string]string{
		"RowText":     RowText(b),
		"DisplayText": DisplayText(b),
		"Inspect":     Inspect(b).Text(),
	} {
		if got != "[1, 2]" {
			t.Errorf("%s = %q, want [1, 2]", name, got)
		}
	}
	if s, err := DebugText(b, nil); err != nil || s != "[1, 2]" {
		t.Errorf("DebugText = %q, %v", s, err)
	}
	if ty := Inspect(b).Type(); ty != "List" {
		t.Errorf("Inspect type = %q, want List", ty)
	}
	nested := Cons[any](b, nil)
	if got := RowText(nested); got != "[[1, 2]]" {
		t.Errorf("a box nested in a list renders %q", got)
	}
	if kids := Inspect(nested).Children(0, 1); len(kids) != 1 || kids[0].Value.Text() != "[1, 2]" {
		t.Errorf("a nested box's child = %+v", kids)
	}
	if BoxDesc("List<Int>") != b.Desc || b.Desc.Kind != KindBoxed {
		t.Error("BoxDesc is not one descriptor per name")
	}
}

// Seeing through a box costs a value that is no box nothing: unboxing,
// comparing and hashing a plain existential (a struct, a scalar) allocate
// exactly what they did.
func TestBox_APlainExistentialAllocatesNothingExtra(t *testing.T) {
	p := particleDesc().Make(int64(1), int64(2), int64(3), int64(4))
	q := particleDesc().Make(int64(1), int64(2), int64(3), int64(4))
	var sink any
	var ok bool
	var h uint64
	for name, f := range map[string]func(){
		"Unbox(struct)": func() { sink = Unbox(p) },
		"Unbox(Int)":    func() { sink = Unbox(int64(7)) },
		"Equal(struct)": func() { ok = Equal(p, q) },
		"Hash(struct)":  func() { h = Hash(p) },
		"Boxed(struct)": func() { ok = Boxed(p) },
		"Unbox(boxed)":  func() { _, b := boxedListFixtureOnce(); sink = Unbox(b) },
		"Equal(boxed)":  func() { _, b := boxedListFixtureOnce(); ok = Equal(b, b) },
	} {
		if allocs := testing.AllocsPerRun(1000, f); allocs != 0 {
			t.Errorf("%s allocates %v times, want 0", name, allocs)
		}
	}
	_, _, _ = sink, ok, h
}

var onceList, onceBox = boxedListFixture()

func boxedListFixtureOnce() (*List[any], *Record) { return onceList, onceBox }
