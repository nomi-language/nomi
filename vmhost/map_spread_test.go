package vmhost_test

import (
	"bytes"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// Map update by spread, `Map{..base, key => value}`, runs as
// `Map.merge(base, Map{key => value})`: the base's entries in their order, a
// literal key replacing the base's value in place, a new key appended in
// the order written.
func TestMapSpread_Runs(t *testing.T) {
	got := runSourceOutput(t, `import std/io

struct Settings {
    name: String
    prefs: Map<String, String>
}

fn with_entry<K, V>(m: Map<K, V>, k: K, v: V) -> Map<K, V> {
    Map{..m, k => v}
}

fn main() {
    base = Map{"a" => 1, "b" => 2}
    io.print(Map{..base, "c" => 3})
    io.print(Map{..base, "a" => 10})
    io.print(Map{..base, "z" => 26, "b" => 20, "c" => 3})
    io.print(base)
    s = Settings{name: "x", prefs: Map{"theme" => "light", "font" => "mono"}}
    dark = #{..s, prefs: Map{..s.prefs, "theme" => "dark"}}
    io.print(dark.prefs)
    io.print(s.prefs)
    nested = Map{"outer" => Map{"k" => 1}, "other" => Map{"q" => 0}}
    inner = Map{"k" => 1}
    io.print(Map{..nested, "outer" => Map{..inner, "j" => 2}})
    io.print(Map{..nested, "outer" => Map{"j" => 2}})
    io.print(with_entry(Map{1 => "one"}, 2, "two"))
    io.print(with_entry(Map{"x" => 1.5}, "x", 2.5))
    scores: Map<String, Maybe<Int>> = Map{"ada" => Some(3)}
    io.print(Map{..scores, "bob" => None})
    lists = Map{"a" => [1]}
    io.print(Map{..lists, "b" => []})
    io.print(Map{..Map.empty(), "a" => 1})
    piped = base |> then fn m -> Map{..m, "p" => 9}
    io.print(piped)
}
`)
	want := `Map{a => 1, b => 2, c => 3}
Map{a => 10, b => 2}
Map{a => 1, b => 20, z => 26, c => 3}
Map{a => 1, b => 2}
Map{theme => dark, font => mono}
Map{theme => light, font => mono}
Map{outer => Map{k => 1, j => 2}, other => Map{q => 0}}
Map{outer => Map{j => 2}, other => Map{q => 0}}
Map{1 => one, 2 => two}
Map{x => 2.5}
Map{ada => Some(3), bob => None}
Map{a => [1], b => []}
Map{a => 1}
Map{a => 1, b => 2, p => 9}
`
	if got != want {
		t.Errorf("output:\n%s\nwant:\n%s", got, want)
	}
}

// In an assertion, both a passing and a failing one.
func TestMapSpread_InAnAssertion(t *testing.T) {
	p, err := vmhost.LoadSource("main_test.nomi", `test "spread equals merge" {
    m = Map{"a" => 1, "b" => 2}
    assert Map{..m, "b" => 5} == Map.merge(m, Map{"b" => 5})
    assert Map{..m, "c" => 3} == m + Map{"c" => 3}
}

test "spread replaces" {
    m = Map{"a" => 1}
    assert Map{..m, "a" => 2} == m
}
`)
	if err != nil {
		t.Fatalf("the front end rejects the program: %v", err)
	}
	var out bytes.Buffer
	cases := p.Cases(&out, vmhost.TestOptions{})
	if len(cases) != 2 {
		t.Fatalf("cases = %d, want 2", len(cases))
	}
	if c := cases[0]; c.Blocked != nil || c.Err != nil {
		t.Errorf("%s: blocked %v, err %v; want a pass", c.Name, c.Blocked, c.Err)
	}
	if c := cases[1]; c.Blocked != nil || c.Err == nil {
		t.Errorf("%s: blocked %v, err %v; want a failed assertion", c.Name, c.Blocked, c.Err)
	}
}
