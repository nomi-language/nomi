package analysis

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// A callback whose result is a generic struct with a parameter the call has
// not solved yet (`(T) -> Reply<R, T>`, R unsolved) builds that struct from a
// literal with no type name, as a direct argument of type `Reply<R, T>` does,
// and the literal's fields solve R (lambdaTailExpected,
// checkTargetTypedStructLit). These pin each shape the body takes: the whole
// body, an `if`'s branches, a `case`'s arms, a variant's payload, and a bare
// variant in an arm after one that named its enum (earlierArmsExpected).
// Each call's result is bound with no expected type, so nothing but the
// literal solves R.
const lambdaStructResultDecls = `struct Reply<R, T>
    answer:    R
    new_state: T
end

enum Kind
    Foo
    Bar
end

enum Turn<T>
    Ready T
    Wait
end

fn through<R, T>(state: T, change: (T) -> Reply<R, T>) -> R
    change(state).answer
end

fn turn<R, T>(state: T, change: (T) -> Turn<Reply<R, T>>) -> Turn<R>
    case change(state)
        .Ready(reply) -> .Ready(reply.answer)
        .Wait         -> .Wait
    end
end
`

func TestLambdaStructResult_SolvesTheCallFromTheLiteral(t *testing.T) {
	cases := []struct {
		name, callee, src string
		args              map[string]string
		built             string
	}{
		{"the whole body", "through", `fn run() -> String
    answer = through(2, fn n -> {answer: "two", new_state: n})
    answer
end
`, map[string]string{"R": "String", "T": "Int"}, "Reply<String, Int>"},
		{"an if's branches", "through", `fn run(start: Bool) -> String
    answer = through(start, fn on -> if on then {answer: "on", new_state: on} else {answer: "off", new_state: on})
    answer
end
`, map[string]string{"R": "String", "T": "Bool"}, "Reply<String, Bool>"},
		{"a case's arms", "through", `fn run() -> Int
    answer = through([1, 2, 3], fn xs ->
        case xs
            []              -> {answer: 0, new_state: []}
            [first, ..rest] -> {answer: first, new_state: rest}
        end
    end)
    answer
end
`, map[string]string{"R": "Int", "T": "List<Int>"}, "Reply<Int, List<Int>>"},
		{"a variant's payload", "turn", `fn run() -> Turn<Int>
    answer = turn([1, 2], fn xs ->
        case xs
            []            -> .Wait
            [key, ..rest] -> .Ready({answer: key, new_state: rest})
        end
    end)
    answer
end
`, map[string]string{"R": "Int", "T": "List<Int>"}, "Reply<Int, List<Int>>"},
		{"a bare variant after a named arm", "through", `fn run() -> Kind
    answer = through(Kind.Foo, fn k ->
        case k
            .Foo -> Reply{answer: Kind.Bar, new_state: k}
            .Bar -> {answer: .Foo, new_state: k}
        end
    end)
    answer
end
`, map[string]string{"R": "Kind", "T": "Kind"}, "Reply<Kind, Kind>"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			fa, nodes := checkNodes(t, lambdaStructResultDecls+tc.src)
			calls := elabCalls(nodes, tc.callee)
			if len(calls) != 1 {
				t.Fatalf("want one call of %s, got %d", tc.callee, len(calls))
			}
			pos, _ := calleeKey(calls[0].Func)
			got := CallTypeArgs(fa.References[pos])
			if len(got) != len(tc.args) {
				t.Errorf("want %d type arguments, got %v", len(tc.args), got)
			}
			for p, ty := range tc.args {
				if got[p] == nil || got[p].String() != ty {
					t.Errorf("%s = %v, want %s", p, got[p], ty)
				}
			}
			var built []string
			for lit, st := range fa.TargetStructs {
				if lit.TypeName == nil {
					built = append(built, st.String())
				}
			}
			if len(built) == 0 {
				t.Fatal("no literal was recorded as building a Reply")
			}
			for _, b := range built {
				if b != tc.built {
					t.Errorf("a literal builds %s, want %s", b, tc.built)
				}
			}
			// Checked without std, Bool has no declaration, which is all
			// ElabNominalUnresolved reports here.
			for _, v := range besidesStdlessOperators(VerifyElaboration(fa, nodes)) {
				if v.Category != ElabNominalUnresolved {
					t.Errorf("want nothing reported, got %v", v)
				}
			}
		})
	}
}

// A literal that does not fit the struct is refused at its fields, with the
// struct's name, as it is at a direct argument.
func TestLambdaStructResult_RefusesAWrongField(t *testing.T) {
	_, errs := checkSource(lambdaStructResultDecls + `fn run() -> String
    answer = through(2, fn n -> {answer: "two", state: n})
    answer
end
`)
	if len(errs) == 0 {
		t.Fatal("the checker accepts a literal with a field Reply does not have")
	}
	for _, want := range []string{"Reply has no field 'state'", "missing field 'new_state' of Reply"} {
		found := false
		for _, e := range errs {
			if strings.Contains(e.Message, want) {
				found = true
			}
		}
		if !found {
			t.Errorf("want %q, got %v", want, errs)
		}
	}
}

// The shapes a61441efb left out. A variant written with its enum's name,
// `Turn.Ready({...})`, is a generic call whose expected type still names
// the outer call's R; its literal builds the Reply as `.Ready({...})`'s
// does (openStructExpected). And an argument the expected struct fixes
// stays what it says, though the field's value is a subtype: in
// `{answer: s, new_state: s}` with `s: Small` where a `Reply<R, Int>` is
// expected, new_state's argument is Int, and only R is solved, to Small
// (checkStructLitAgainstStruct). A literal written with the struct's name
// builds the same.
func TestLambdaStructResult_QualifiedVariantAndFixedArguments(t *testing.T) {
	const small = `subtype Small Int
    when fn _ -> True
end

`
	cases := []struct {
		name, callee, src string
		args              map[string]string
		built             string
	}{
		{"a qualified variant's payload", "turn", `fn run() -> Turn<Int>
    answer = turn([1, 2], fn xs ->
        case xs
            []            -> Turn.Wait
            [key, ..rest] -> Turn.Ready({answer: key, new_state: rest})
        end
    end)
    answer
end
`, map[string]string{"R": "Int", "T": "List<Int>"}, "Reply<Int, List<Int>>"},
		{"a qualified variant's payload in an if", "turn", `fn run(s: Small) -> Turn<Small>
    answer = turn(3, fn n -> if n > 2 then Turn.Ready({answer: s, new_state: s}) else Turn.Wait)
    answer
end
`, map[string]string{"R": "Small", "T": "Int"}, "Reply<Small, Int>"},
		{"a fixed argument, unnamed", "through", `fn run(s: Small) -> Small
    answer = through(3, fn _ -> {answer: s, new_state: s})
    answer
end
`, map[string]string{"R": "Small", "T": "Int"}, "Reply<Small, Int>"},
		{"a fixed argument, through an if", "through", `fn run(s: Small) -> Int
    answer = through(3, fn n -> if n > 2 then {answer: n, new_state: s} else {answer: 0, new_state: 0})
    answer
end
`, map[string]string{"R": "Int", "T": "Int"}, "Reply<Int, Int>"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			fa, nodes := checkNodes(t, small+lambdaStructResultDecls+tc.src)
			calls := elabCalls(nodes, tc.callee)
			if len(calls) != 1 {
				t.Fatalf("want one call of %s, got %d", tc.callee, len(calls))
			}
			pos, _ := calleeKey(calls[0].Func)
			got := CallTypeArgs(fa.References[pos])
			if len(got) != len(tc.args) {
				t.Errorf("want %d type arguments, got %v", len(tc.args), got)
			}
			for p, ty := range tc.args {
				if got[p] == nil || got[p].String() != ty {
					t.Errorf("%s = %v, want %s", p, got[p], ty)
				}
			}
			var built []string
			for lit, st := range fa.TargetStructs {
				if lit.TypeName == nil {
					built = append(built, st.String())
				}
			}
			if len(built) == 0 {
				t.Fatal("no literal was recorded as building a Reply")
			}
			for _, b := range built {
				if b != tc.built {
					t.Errorf("a literal builds %s, want %s", b, tc.built)
				}
			}
			// Small's rule, on the first three lines, names True, which
			// has no declaration without std.
			for _, v := range besidesStdlessOperators(VerifyElaboration(fa, nodes)) {
				if v.Category != ElabNominalUnresolved && v.Line > 3 {
					t.Errorf("want nothing reported, got %v", v)
				}
			}
		})
	}
}

// A literal written with the struct's name, where a `Reply<R, Int>` is
// expected, keeps the Int as the unnamed one does: both are Reply<Small,
// Int>, and the call solves R as Small.
func TestLambdaStructResult_ANamedLiteralKeepsAFixedArgument(t *testing.T) {
	fa, nodes := checkNodes(t, `subtype Small Int
    when fn _ -> True
end

`+lambdaStructResultDecls+`fn run(s: Small) -> Small
    answer = through(3, fn _ -> Reply{answer: s, new_state: s})
    answer
end
`)
	calls := elabCalls(nodes, "through")
	if len(calls) != 1 {
		t.Fatalf("want one call of through, got %d", len(calls))
	}
	pos, _ := calleeKey(calls[0].Func)
	got := CallTypeArgs(fa.References[pos])
	for p, ty := range map[string]string{"R": "Small", "T": "Int"} {
		if got[p] == nil || got[p].String() != ty {
			t.Errorf("%s = %v, want %s", p, got[p], ty)
		}
	}
	var lit ast.Node
	ast.Inspect(nodes[len(nodes)-1], func(n ast.Node) bool {
		if sl, ok := n.(*ast.StructLit); ok && sl.TypeName != nil {
			lit = sl
		}
		return lit == nil
	})
	if lit == nil {
		t.Fatal("no named literal found")
	}
	if ty := fa.ExprTypes[lit]; ty == nil || ty.String() != "Reply<Small, Int>" {
		t.Errorf("Reply{...} is %v, want Reply<Small, Int>", ty)
	}
}

// A value that does not fit the argument the expected struct fixes is
// refused at its field, as it is when every argument is known.
func TestLambdaStructResult_RefusesAValueTheFixedArgumentDoesNotTake(t *testing.T) {
	_, errs := checkSource(lambdaStructResultDecls + `fn run() -> String
    answer = through(2, fn n -> {answer: "two", new_state: "three"})
    answer
end
`)
	want := "field 'new_state' of Reply: expected Int, got String"
	for _, e := range errs {
		if strings.Contains(e.Message, want) {
			return
		}
	}
	t.Errorf("want %q, got %v", want, errs)
}
