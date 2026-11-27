package vmhost

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// A generic type or subtype over another generic one runs at its own type
// arguments whatever the two declarations name their parameters, and a
// generic call form solves its arguments from a value that is already what
// it builds.
func TestSubtype_AGenericChainRunsAtItsOwnArguments(t *testing.T) {
	const src = `type Short<T> List<T> when fn xs -> List.length(xs) < 4

type Tiny<T> Short<T> when fn Short(xs) -> List.length(xs) < 2

subtype S<T> List<T> when fn xs -> List.length(xs) < 4

subtype S2<T> S<T> when fn xs -> List.length(xs) < 3

subtype S3<T> S2<T> when fn xs -> List.length(xs) < 2

type Pair<A, B> (A, B)

type Flip<A, B> Pair<B, A> when fn Pair(_, _) -> True

type Held<T> S<T>

fn held(xs: S<String>) -> Held<String>
    xs |> Held()
end

fn main()
    dbg Tiny(["a"])
    dbg Tiny(Short["b"])
    dbg S3(["c"])
    dbg S3["d"]
    dbg Flip(Pair("e", 1))
    dbg held(["f"])
    dbg Held(S["g"])
    dbg Held(S([1]))
end
`
	p, err := LoadSource("main", src)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 22: Tiny(["a"]) = Tiny(Short(["a"]))`,
		`dbg line 23: Tiny(Short["b"]) = Tiny(Short(["b"]))`,
		`dbg line 24: S3(["c"]) = ["c"]`,
		`dbg line 25: S3["d"] = ["d"]`,
		`dbg line 26: Flip(Pair("e", 1)) = Flip(Pair("e", 1))`,
		`dbg line 27: held(["f"]) = Held(["f"])`,
		`dbg line 28: Held(S["g"]) = Held(["g"])`,
		`dbg line 29: Held(S([1])) = Held([1])`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
	// A literal that breaks a rule of the chain is refused at its arguments.
	ds := literalDiagnostics(t, strings.Replace(src, `dbg Tiny(["a"])`, `dbg Tiny(["a", "b"])`, 1))
	const broken = "this Tiny<String> literal breaks its rule: `fn Short(xs) -> List.length(xs) < 2` is false"
	if len(ds) != 1 || ds[0].Message != broken {
		t.Errorf("diagnostics = %v, want one reading %q", ds, broken)
	}
}

// The chain runs with its declarations in either order in one file, with
// the outer one declared before the inner, and across files that import
// each other, and a type with a rule over a generic subtype takes the
// subtype's named literal.
func TestSubtype_AGenericChainRunsInEveryArrangement(t *testing.T) {
	const inner = "type Short<T> List<T> when fn xs -> List.length(xs) < 4\n\n"
	const outer = "type Tiny<T> Short<T> when fn Short(xs) -> List.length(xs) < 2\n\n"
	const sub = "subtype S<T> List<T> when fn xs -> List.length(xs) < 4\n\n"
	const over = "type Over<T> S<T> when fn xs -> List.length(xs) < 2\n\n"
	const body = `fn main()
    dbg Tiny(["a"])
    dbg Tiny(Short["b"])
    dbg Tiny(Short(["c"]))
    t: Tiny<Int> = Tiny([1])
    dbg t
    dbg Over(["d"])
    dbg Over(S["e"])
    o: Over<Int> = Over(S[2])
    dbg o
end
`
	run := func(t *testing.T, files map[string]string) string {
		t.Helper()
		dir := t.TempDir()
		for name, src := range files {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		p, err := Load(filepath.Join(dir, "main.nomi"))
		if err != nil {
			t.Fatalf("the front end or the literal checks reject this: %v", err)
		}
		var out strings.Builder
		if err := p.Run(context.Background(), &out, nil, false); err != nil {
			t.Fatal(err)
		}
		// The values, without the line each `dbg` stands on.
		var values []string
		for _, line := range strings.Split(strings.TrimSpace(out.String()), "\n") {
			_, value, _ := strings.Cut(line, " = ")
			values = append(values, value)
		}
		return strings.Join(values, "\n")
	}
	want := strings.Join([]string{
		`Tiny(Short(["a"]))`, `Tiny(Short(["b"]))`, `Tiny(Short(["c"]))`, `Tiny(Short([1]))`,
		`Over(["d"])`, `Over(["e"])`, `Over([2])`,
	}, "\n")
	for _, tc := range []struct {
		name  string
		files map[string]string
	}{
		{"the inner declared first", map[string]string{"main.nomi": inner + outer + sub + over + body}},
		{"the outer declared first", map[string]string{"main.nomi": outer + inner + over + sub + body}},
		{"the declarations after their uses", map[string]string{"main.nomi": body + "\n" + over + outer + sub + inner}},
		{"the inner in another file", map[string]string{
			"shorts.nomi": "pub " + inner + "pub " + sub,
			"main.nomi":   "import shorts.{S, Short}\n\n" + outer + over + body,
		}},
		{"each in a file of its own", map[string]string{
			"shorts.nomi": "pub " + inner + "pub " + sub,
			"tinys.nomi":  "import shorts.{S, Short}\n\npub " + outer + "pub " + over,
			"main.nomi":   "import shorts.{S, Short}\nimport tinys.{Over, Tiny}\n\n" + body,
		}},
		{"two files that import each other", map[string]string{
			"shorts.nomi": "import tinys.{Tiny}\n\npub " + inner + "pub " + sub + "pub fn one() -> Tiny<String>\n    Tiny([\"k\"])\nend\n",
			"tinys.nomi":  "import shorts.{S, Short}\n\npub " + outer + "pub " + over,
			"main.nomi":   "import shorts\nimport shorts.{S, Short}\nimport tinys.{Over, Tiny}\n\n" + strings.Replace(body, "    dbg Tiny([\"a\"])\n", "    dbg shorts.one() == Tiny([\"k\"])\n    dbg Tiny([\"a\"])\n", 1),
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := run(t, tc.files)
			if tc.name == "two files that import each other" {
				got = strings.TrimPrefix(got, "True\n")
			}
			if got != want {
				t.Errorf("output =\n%s\nwant\n%s", got, want)
			}
		})
	}
}

// A refusal at a generic call form names the instance the program wrote,
// never `_`.
func TestSubtype_AGenericRefusalNamesTheInstance(t *testing.T) {
	const decls = `subtype Short<T> List<T> when fn xs -> List.length(xs) < 4

subtype Tiny<T> Short<T> when fn xs -> List.length(xs) < 2

type Held<T> Short<T> when fn xs -> List.length(xs) < 2

`
	for _, tc := range []struct{ name, body, want string }{
		{"a subtype's call form given the call form of the subtype it narrows", `    dbg Tiny(Short(["a"]))` + "\n",
			"Tiny(...) takes a literal of List<String>, and `Short([\"a\"])` is a literal of Short<String>"},
		{"a type's call form given the call form of the subtype it wraps", `    dbg Held(Short(["a"]))` + "\n",
			"Held(...) takes a literal of List<String>, and `Short([\"a\"])` is a literal of Short<String>"},
		{"a value of another shape", "    dbg Held(5)\n", "type mismatch: expected Held<T>, got Int"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Fatalf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}
