package hostgen

import (
	"go/parser"
	"go/token"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/rt"
)

func paramID(x rt.Value) rt.Value                                                       { return x }
func paramLastOr(xs *rt.List[any], d rt.Value) rt.Value                                 { return d }
func paramApply(_ *rt.Frame, x rt.Value, f func(*rt.Frame, rt.Value) rt.Value) rt.Value { return x }
func paramReadPair(p struct {
	F0 rt.Int
	F1 rt.Value
}) rt.Value {
	return p.F1
}
func paramStep(_ *rt.Frame, s rt.Value, f func(*rt.Frame, rt.Value) rt.Result[struct {
	F0 rt.Int
	F1 rt.Value
}, string]) rt.Value {
	return s
}
func paramPair(x rt.Value) (rt.Int, rt.Value) { return rt.Int{}, x }
func paramTuple(x rt.Value) struct {
	F0 rt.Int
	F1 rt.Value
} {
	return struct {
		F0 rt.Int
		F1 rt.Value
	}{F1: x}
}
func paramWrap(x rt.Value) rt.Option[rt.Value] { return rt.Option[rt.Value]{} }
func paramGive(_ *rt.Frame, f func(*rt.Frame, struct {
	F0 rt.Int
	F1 rt.Value
}) rt.Int) rt.Int {
	return rt.Int{}
}
func paramInt(x int64) int64 { return x }

// TestTypeParametersCrossAsTheMachinesValue holds where a generic host
// function's type parameter may cross: as a parameter or the result, as a
// callback's argument or result, and anywhere in a value the program built
// and the adapter reads, each as rt.Value untouched. A type parameter of
// the generic host type whose body declares the function crosses as one of
// the function's own. Inside a tuple, a
// struct or an Option or Result the adapter builds, generation refuses it
// and says why: such a record's layout differs per instance.
func TestTypeParametersCrossAsTheMachinesValue(t *testing.T) {
	const source = `pub host fn id<T>(x: T) -> T
pub host fn last_or<T>(xs: List<T>, fallback: T) -> T
pub host fn apply<T, R>(x: T, f: (T) -> R) -> R
pub host fn read_pair<T>(p: (Int, T)) -> T
pub host fn step<S>(state: S, f: (S) -> Result<(Int, S), String>) -> S
pub host fn pair<T>(x: T) -> (Int, T)
pub host fn wrap<T>(x: T) -> Option<T>
pub host fn give<T>(f: ((Int, T)) -> Int) -> Int

pub host type Box<T>
    host fn peek(fallback: T) -> T
end
`
	table := func(rows ...FuncRow) Table {
		return Table{
			Package: "x",
			Source: func(m string) ([]byte, bool) {
				if m == "t" {
					return []byte(source), true
				}
				return stdSource(m)
			},
			Funcs:    rows,
			ModuleOf: func(FuncRow) (string, error) { return "t", nil },
		}
	}
	allowed := []FuncRow{
		{Name: "t.id", Fn: paramID},
		{Name: "t.last_or", Fn: paramLastOr},
		{Name: "t.apply", Fn: paramApply},
		{Name: "t.read_pair", Fn: paramReadPair},
		{Name: "t.step", Fn: paramStep},
		{Name: "t.Box.peek", Fn: paramID},
	}
	src, err := Generate(table(allowed...))
	if err != nil {
		t.Fatalf("a type parameter where it crosses untouched is refused: %v", err)
	}
	if _, err := parser.ParseFile(token.NewFileSet(), "x.go", src, 0); err != nil {
		t.Fatalf("the generated file does not parse: %v\n%s", err, src)
	}
	text := string(src)
	for _, want := range []string{
		// A parameter and a result pass through as they are.
		"(fr *rt.Frame, v rt.Value) (out rt.Value, err error) {\n\treturn v, nil\n}",
		"(v rt.Value) (rt.Value, error) {\n\treturn v, nil\n}",
		// A callback hands the machine its argument and reads its result.
		"func(fr *rt.Frame, p0 rt.Value) rt.Value",
	} {
		if !strings.Contains(text, want) {
			t.Errorf("the generated file has no %q:\n%s", want, text)
		}
	}

	refused := []struct {
		row  FuncRow
		want string
	}{
		{FuncRow{Name: "t.pair", Fn: paramPair}, "type parameter T is in a record the adapter builds"},
		{FuncRow{Name: "t.pair", Fn: paramTuple}, "type parameter T is in a record the adapter builds"},
		{FuncRow{Name: "t.wrap", Fn: paramWrap}, "type parameter T is in a record the adapter builds"},
		{FuncRow{Name: "t.give", Fn: paramGive}, "type parameter T is in a record the adapter builds"},
		{FuncRow{Name: "t.id", Fn: paramInt}, "type parameter T crosses as Go rt.Value, not int64"},
	}
	for _, c := range refused {
		_, err := Generate(table(c.row))
		if err == nil {
			t.Errorf("%s: generated an adapter for %T", c.row.Name, c.row.Fn)
			continue
		}
		if !strings.HasPrefix(err.Error(), c.row.Name+": ") || !strings.Contains(err.Error(), c.want) {
			t.Errorf("%s: refusal %q does not name the binding and say %q", c.row.Name, err, c.want)
		}
	}
}
