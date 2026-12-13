package hostgen

import (
	"reflect"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/rt"
)

// TestTaggedLayoutMatchesRtTagConstants holds the tag the generator assigns
// each variant of a tagged-struct enum (declaration position plus one) to
// the constant Go itself spells for that variant: rt's enums, and
// std::picture's Step, which internal/stdcanvas reads a frame as. The
// generator derives its tag from the Nomi declaration and Go writes its own;
// this is where the two meet.
func TestTaggedLayoutMatchesRtTagConstants(t *testing.T) {
	cases := []struct {
		module, enum string
		goType       reflect.Type
		tags         map[string]uint8
	}{
		{"json", "Json", reflect.TypeFor[rt.Json](), map[string]uint8{
			"String": rt.TagJsonString, "Int": rt.TagJsonInt, "Float": rt.TagJsonFloat, "Bool": rt.TagJsonBool,
			"Arr": rt.TagJsonArr, "Obj": rt.TagJsonObj, "Null": rt.TagJsonNull}},
		{"comparable", "Ordering", reflect.TypeFor[rt.Ordering](), map[string]uint8{
			"Less": rt.TagLess, "Equal": rt.TagEqual, "Greater": rt.TagGreater}},
		{"supervisors", "Restart", reflect.TypeFor[rt.Restart](), map[string]uint8{
			"Temporary": rt.TagTemporary, "Transient": rt.TagTransient, "Permanent": rt.TagPermanent}},
		{"supervisors", "Backoff", reflect.TypeFor[rt.Backoff](), map[string]uint8{
			"Exponential": rt.TagExponential}},
		{"supervisors", "GiveUp", reflect.TypeFor[rt.GiveUp](), map[string]uint8{
			"Report": rt.TagReport, "Exit": rt.TagExit}},
		{"supervisors", "Wait", reflect.TypeFor[rt.Wait](), map[string]uint8{
			"Forever": rt.TagForever, "UpTo": rt.TagUpTo}},
		{"supervisors", "FlushOutcome", reflect.TypeFor[rt.FlushOutcome](), map[string]uint8{
			"Flushed": rt.TagFlushed, "TimedOut": rt.TagTimedOut}},
		{"picture", "Step", reflect.TypeFor[stdcanvas.Step](), map[string]uint8{
			"Save": uint8(stdcanvas.OpSave), "Restore": uint8(stdcanvas.OpRestore), "Move": uint8(stdcanvas.OpMove),
			"Turn": uint8(stdcanvas.OpTurn), "Scale": uint8(stdcanvas.OpScale), "Opacity": uint8(stdcanvas.OpOpacity),
			"Circle": uint8(stdcanvas.OpCircle), "Rectangle": uint8(stdcanvas.OpRectangle), "Oval": uint8(stdcanvas.OpOval),
			"Line": uint8(stdcanvas.OpLine), "Text": uint8(stdcanvas.OpText), "Polygon": uint8(stdcanvas.OpPolygon),
			"Curve": uint8(stdcanvas.OpCurve)}},
		{"picture", "Face", reflect.TypeFor[stdcanvas.Face](), map[string]uint8{
			"Sans": stdcanvas.FaceSans, "Serif": stdcanvas.FaceSerif, "Monospace": stdcanvas.FaceMonospace}},
		{"picture", "Weight", reflect.TypeFor[stdcanvas.Weight](), map[string]uint8{
			"Regular": stdcanvas.WeightRegular, "Bold": stdcanvas.WeightBold}},
		{"picture", "Anchor", reflect.TypeFor[stdcanvas.Anchor](), map[string]uint8{
			"Left": stdcanvas.AnchorLeft, "Center": stdcanvas.AnchorCenter, "Right": stdcanvas.AnchorRight}},
	}
	var mods []*Module
	load := func(name string) *Module {
		src, ok := stdSource(name)
		if !ok {
			t.Fatalf("no std/%s", name)
		}
		nodes, err := parser.Parse(lexer.Lex(string(src)))
		if err != nil {
			t.Fatal(err)
		}
		return &Module{Name: name, Nodes: nodes}
	}
	for _, name := range []string{"json", "comparable", "supervisors", "duration", "option", "results",
		"picture", "angle", "bool", "debug", "equatable", "float", "int", "iter", "lists", "strings"} {
		mods = append(mods, load(name))
	}
	res := NewResolver(mods...)
	for _, c := range cases {
		s, err := res.named(res.Modules[c.module], c.enum, nil)
		if err != nil {
			t.Fatalf("%s: %v", c.enum, err)
		}
		tvs, err := taggedLayout(s, c.goType)
		if err != nil {
			t.Fatalf("%s: %v", c.enum, err)
		}
		if len(tvs) != len(c.tags) {
			t.Errorf("%s: %d variants, rt spells %d", c.enum, len(tvs), len(c.tags))
		}
		for _, tv := range tvs {
			if want, ok := c.tags[tv.Name]; !ok || int(want) != tv.tag {
				t.Errorf("%s.%s: the generator writes tag %d, rt spells %d", c.enum, tv.Name, tv.tag, want)
			}
		}
	}
}

// TestTaggedLayoutRefusesDrift plants a Go tagged struct that disagrees with
// its enum each way and requires generation to refuse.
func TestTaggedLayoutRefusesDrift(t *testing.T) {
	src := `pub enum Shape
  Dot
  Circle Float
end
`
	nodes, err := parser.Parse(lexer.Lex(src))
	if err != nil {
		t.Fatal(err)
	}
	res := NewResolver(&Module{Name: "t", Nodes: nodes})
	s, err := res.named(res.Modules["t"], "Shape", nil)
	if err != nil {
		t.Fatal(err)
	}
	// rt.Wait has an UpTo field no variant of Shape claims, and no Circle.
	if _, err := taggedLayout(s, reflect.TypeFor[rt.Wait]()); err == nil || !strings.Contains(err.Error(), "has no field for t.Shape.Circle") {
		t.Errorf("a missing payload field: %v", err)
	}
	// A struct whose first field is no uint8 tag is not the encoding.
	type local struct{ Name string }
	if _, err := taggedLayout(s, reflect.TypeFor[local]()); err == nil || !strings.Contains(err.Error(), "whose first field is its tag") {
		t.Errorf("a struct with no tag: %v", err)
	}
	// An enum whose variants all fit, against a Go struct with a field none
	// of them claims.
	bare := `pub enum Two
  A
  B
end
`
	nodes, _ = parser.Parse(lexer.Lex(bare))
	res = NewResolver(&Module{Name: "u", Nodes: nodes})
	two, err := res.named(res.Modules["u"], "Two", nil)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := taggedLayout(two, reflect.TypeFor[rt.Wait]()); err == nil || !strings.Contains(err.Error(), "which no variant of u.Two claims") {
		t.Errorf("an unclaimed Go field: %v", err)
	}
}
