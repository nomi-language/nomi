package analysis_test

import "testing"

// A tuple, an anonymous struct or a function has no impl of its own, so it
// meets no program-declared interface bound, and std's Equatable, Hashable,
// Comparable and Display only through its parts (spec: Bounds and dispatch
// in generic code). Each rejection is at the call and says why.
func TestStructuralTypesAtABoundRejectWhatTheyDoNotImplement(t *testing.T) {
	const decls = `interface Shape {
  fn area(value: self) -> Int
}

struct Q {
  a: Int
}

fn total<T>(x: T) -> Int where T: Shape {
  Shape.area(x)
}

fn h<T>(_x: T) -> Int where T: Hashable {
  1
}

fn e<T>(_x: T) -> Int where T: Equatable {
  1
}

fn inc(x: Int) -> Int {
  x + 1
}
`
	cases := []struct {
		name, body, want string
	}{
		{"a tuple at a program interface", `total(#(1, 2))`,
			"#(Int, Int) does not implement Shape (required by `where T: Shape`)\n" +
				"help: no impl can be written for a tuple, which implements only Equatable, Hashable, Comparable and Display, each when every element does; declare a struct of your own that implements `Shape`"},
		{"an anonymous struct at a program interface", `total(#{a: 1})`,
			"#{a: Int} does not implement Shape (required by `where T: Shape`)\n" +
				"help: no impl can be written for an anonymous struct"},
		{"a function at a program interface", `total(inc)`,
			"(Int) -> Int does not implement Shape (required by `where T: Shape`)\n" +
				"help: a function value implements no interface but Debug"},
		{"a tuple with a struct without Hashable", `h(#(1, Q{a: 1}))`,
			"#(Int, Q) does not implement Hashable (required by `where T: Hashable`)\n" +
				"help: `#(Int, Q)` is Hashable when each element is, and `Q` is not: add `derive Hashable` to `Q`"},
		{"a tuple with a struct without Equatable", `e(#(Q{a: 1}, 2))`,
			"#(Q, Int) does not implement Equatable (required by `where T: Equatable`)\n" +
				"help: `#(Q, Int)` is Equatable when each element is, and `Q` is not: add `derive Equatable` to `Q`"},
		{"a nested tuple with a struct without Hashable", `h(#(1, #("a", Q{a: 1})))`,
			"#(Int, #(String, Q)) does not implement Hashable (required by `where T: Hashable`)"},
		{"an anonymous struct with a struct without Hashable", `h(#{q: Q{a: 1}})`,
			"#{q: Q} does not implement Hashable (required by `where T: Hashable`)\n" +
				"help: `#{q: Q}` is Hashable when each field is, and `Q` is not"},
		{"a tuple with a function", `h(#(1, inc))`,
			"#(Int, (Int) -> Int) does not implement Hashable (required by `where T: Hashable`)"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			src := decls + "\nfn run() -> Int {\n  " + tc.body + "\n}\n"
			fa := buildWithStdlibForDerive(src)
			if !hasErrSubstring(fa.TypeErrors, tc.want) {
				t.Fatalf("the checker admits %s, or rejects it with another message; want %q, got:\n%s",
					tc.body, tc.want, errorsText(fa.TypeErrors))
			}
		})
	}
}

// A tuple whose elements all meet one of std's structural interfaces meets
// it, at a bound and nested in a std type whose impl bounds its argument,
// and so does an anonymous struct for Equatable, Hashable and Display.
func TestStructuralTypesAtABoundAdmitWhatTheirPartsImplement(t *testing.T) {
	const decls = `struct P {
  a: Int
}

derive Equatable for P
derive Hashable for P

fn h<T>(_x: T) -> Int where T: Hashable {
  1
}

fn e<T>(_x: T) -> Int where T: Equatable {
  1
}

fn c<T>(_x: T) -> Int where T: Comparable {
  1
}

fn d<T>(_x: T) -> Int where T: Display {
  1
}
`
	for _, body := range []string{
		`h(#(1, "a"))`,
		`h(#(1, #("a", 2.0)))`,
		`h(#(P{a: 1}, 2))`,
		`h(Some(#(1, 2)))`,
		`h([#(1, 2)])`,
		`h(#{a: 1, b: "x"})`,
		`e(#(1, [P{a: 1}]))`,
		`e([#(1, 2)])`,
		`c(#(1, "a"))`,
		`c([#(1, "a")])`,
		`d(#(1, "a"))`,
		`d(#{a: 1})`,
	} {
		t.Run(body, func(t *testing.T) {
			src := decls + "\nfn run() -> Int {\n  " + body + "\n}\n"
			fa := buildWithStdlibForDerive(src)
			if len(fa.TypeErrors) != 0 {
				t.Fatalf("the checker rejects %s:\n%s", body, errorsText(fa.TypeErrors))
			}
		})
	}
}
