package analysis_test

import (
	"fmt"
	"strings"
	"testing"
)

// A help that says how to build a value names only forms the file can
// write. Outside an opaque type's file its call form, its literal, its
// variants and its `option_from` are that file's, so every such help points at
// the functions the file exports, and a type built from an opaque type is
// helped with its own `option_from` on a value one of them answered. One rule
// answers them all (opaqueBuildHelp).

const opaqueHelpLib = `pub opaque type Meters Int end

pub opaque type Percent Int
    when fn n -> n <= 100
end

pub opaque type Ids List<Int> end

pub opaque struct Date
    year: Int
end

pub opaque struct Span
    low:  Int
    high: Int
    when fn s -> s.low <= s.high
end

pub opaque enum Status
    Active
    Boxed{w: Int}
end

pub type Open Int end

pub fn meters(n: Int) -> Meters
    Meters(n)
end
`

const opaqueHelpHead = `import lib
import lib.{Date, Ids, Meters, Open, Percent, Span, Status}

subtype Far Meters
    when fn _ -> True
end

type Mine Meters
    when fn _ -> True
end

type Ours Open
    when fn _ -> True
end

interface Twice
    fn twice(value: self) -> self
end

impl Twice for Meters
    fn twice(m: Meters) -> Meters
        %s
    end
end

fn use(_m: Meters, _d: Option<Date>, _i: Option<Ids>, _p: Option<Percent>, _s: Option<Span>, _t: Option<Status>) -> Int
    1
end

fn main()
    n = use(lib.meters(1), None, None, None, None, None)
    m = lib.meters(n)
%s    dbg m == m
end
`

func TestOpaqueHelp_NamesOnlyFormsTheFileCanWrite(t *testing.T) {
	const opaque = "%s is opaque outside `lib.nomi`: build one with a function that file exports"
	const private = "constructor of opaque type '%s' is private to `lib.nomi` — use an exported constructor function"
	for _, tc := range []struct {
		name, impl, body string
		// want is the errors in order, each a message and the help it
		// carries, "" for none.
		want [][2]string
	}{
		{"a struct literal headed by an opaque type", "m", "    _a = Meters{value: 1}\n",
			[][2]string{{"`Meters` is a distinct type, not a struct, so a struct literal cannot build it", fmt.Sprintf(opaque, "Meters")}}},
		{"a struct literal headed by an opaque type over a list", "m", "    _a = Ids{value: 1}\n",
			[][2]string{{"`Ids` is a distinct type, not a struct, so a struct literal cannot build it", fmt.Sprintf(opaque, "Ids")}}},
		{"a struct literal headed by an opaque enum", "m", "    _a = Status{code: 1}\n",
			[][2]string{{"`Status` is an enum, not a struct, so a struct literal cannot build it", fmt.Sprintf(opaque, "Status")}}},
		{"a struct literal headed by a subtype of an opaque type", "m", "    _a = Far{value: 1}\n",
			[][2]string{{"`Far` is a subtype of Meters, not a struct, so a struct literal cannot build it",
				"Far is a subtype of Meters, which is opaque outside `lib.nomi`: get a Meters from a function that file exports, and check it with `Far.option_from(...)`"}}},
		{"a struct literal headed by a type built from an opaque type", "m", "    _a = Mine{value: 1}\n",
			[][2]string{{"`Mine` is a distinct type, not a struct, so a struct literal cannot build it",
				"Mine is built from a Meters, which is opaque outside `lib.nomi`: get a Meters from a function that file exports, and check it with `Mine.option_from(...)`"}}},
		{"a struct literal headed by a type the file builds", "m", "    _a = Ours{value: 1}\n",
			[][2]string{{"`Ours` is a distinct type, not a struct, so a struct literal cannot build it", "build one with `Ours(...)`"}}},
		{"a value of the opaque type where a type built from it is expected", "m", "    _a: Mine = m\n",
			[][2]string{{"type mismatch: expected Mine, got Meters",
				"Mine is built from a Meters, which is opaque outside `lib.nomi`: get a Meters from a function that file exports, and check it with `Mine.option_from(...)`"}}},
		{"an opaque enum named as a value", "m", "    _a = Status\n",
			[][2]string{{"`Status` is a type, not a value", fmt.Sprintf(opaque, "Status")}}},
		{"an opaque enum called", "m", "    _a = Status(1)\n",
			[][2]string{{"`Status` is a type, not a function", fmt.Sprintf(opaque, "Status")}}},
		{"an opaque struct named as a value", "m", "    _a = Date\n",
			[][2]string{{"`Date` is a type, not a value", fmt.Sprintf(opaque, "Date")}}},
		{"`self(...)` in an impl for an opaque type", "self(m)", "",
			[][2]string{{"`self(...)` only appears in an interface's default function", fmt.Sprintf(opaque, "Meters")}}},
		{"a computed value piped into an opaque type's call form", "m", "    _a = n |> Percent()\n",
			[][2]string{{fmt.Sprintf(private, "Percent"), ""}}},
		{"a computed value given to an opaque type's call form", "m", "    _a = Percent(n)\n",
			[][2]string{{fmt.Sprintf(private, "Percent"), ""}}},
		{"an opaque validated struct's literal with a computed field", "m", "    _a = Span{low: n, high: 2}\n",
			[][2]string{{fmt.Sprintf(private, "Span"), ""}}},
		{"an opaque validated struct's call form with a computed field", "m", "    _a = Span({low: n, high: 2})\n",
			[][2]string{{fmt.Sprintf(private, "Span"), ""}}},
		{"an opaque validated struct's unnamed literal with a computed field", "m", "    _a: Span = {low: n, high: 2}\n",
			[][2]string{{fmt.Sprintf(private, "Span"), ""}}},
		{"a struct-shaped variant of an opaque enum as a function", "m", "    _a: List<Status> = Iter.map([{w: 1}], Status.Boxed) |> Iter.to_list()\n",
			[][2]string{{fmt.Sprintf(private, "Status"), ""}}},
		{"a struct-shaped variant of an opaque enum called on two arguments", "m", "    _a = Status.Boxed(1, 2)\n",
			[][2]string{{fmt.Sprintf(private, "Status"), ""}}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			main := fmt.Sprintf(opaqueHelpHead, tc.impl, tc.body)
			_, errs := opaqueProject(t, map[string]string{"lib.nomi": opaqueHelpLib, "main.nomi": main})
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			var got [][2]string
			for _, e := range errs {
				got = append(got, [2]string{e.Message, strings.Join(e.Hints, " | ")})
			}
			if len(got) != len(tc.want) {
				t.Fatalf("errors %q, want %q", got, tc.want)
			}
			for i := range got {
				if got[i] != tc.want[i] {
					t.Errorf("error %d is %q, want %q", i, got[i], tc.want[i])
				}
			}
		})
	}
}

// Inside its own file an opaque type's forms are the file's to write, and
// the help names them.
func TestOpaqueHelp_TheTypesOwnFileNamesItsForms(t *testing.T) {
	const src = `pub opaque struct Date
    year: Int
end

pub opaque type Meters Int end

fn main()
    _a = Date
    _b = Meters{value: 1}
end
`
	_, errs := checkSubtypeLits(src)
	want := [][2]string{
		{"`Date` is a type, not a value", "build a value with `Date{...}`"},
		{"`Meters` is a distinct type, not a struct, so a struct literal cannot build it", "build one with `Meters(...)`"},
	}
	if len(errs) != len(want) {
		t.Fatalf("errors %v, want %q", errs, want)
	}
	for i, e := range errs {
		if got := [2]string{e.Message, strings.Join(e.Hints, " | ")}; got != want[i] {
			t.Errorf("error %d is %q, want %q", i, got, want[i])
		}
	}
}

// What the helps name checks: a value a function of the opaque type's file
// answered, given to the `option_from` of a type built from it.
func TestOpaqueHelp_WhatTheHelpNamesChecks(t *testing.T) {
	main := fmt.Sprintf(opaqueHelpHead, "m", "    _a = Mine.option_from(m)\n    _b = Far.option_from(m)\n")
	if _, errs := opaqueProject(t, map[string]string{"lib.nomi": opaqueHelpLib, "main.nomi": main}); len(errs) != 0 {
		t.Fatalf("the checker rejects the forms the helps name: %v", errs)
	}
}
