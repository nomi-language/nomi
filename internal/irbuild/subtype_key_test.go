package irbuild

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// Every step of a literal's site names its type's declaration by the key
// the declaration's rule site has (subtypeKey), whatever the type is: a
// subtype, a validated type, a validated struct, generic or not. vmhost
// marks a rule it refuses by that key and passes over the literals whose
// step has it, so a rule with effects is reported once.
func TestSubtypeKey_EveryStepHasItsDeclarationsKey(t *testing.T) {
	const src = `subtype Wee Int
    when fn n -> n < 10
end

type Loud Int
    when fn n -> n > 0
end

type Pct Wee
    when fn n -> n <= 5
end

struct Span
    low: Int
    high: Int
    when fn s -> s.low <= s.high
end

subtype Tight Span
    when fn s -> s.high - s.low < 3
end

subtype Many<T> List<T>
    when fn xs -> not Iter.empty?(xs)
end

type Short<T> List<T>
    when fn xs -> List.length(xs) < 3
end

fn main()
    a: Wee = 5
    dbg (a, Loud(5), Pct(Wee(3)), Span{low: 1, high: 2}, Tight{low: 1, high: 2})
    m: Many<Int> = [1]
    dbg (m, Short[1])
end
`
	path := filepath.Join(t.TempDir(), "main.nomi")
	if err := os.WriteFile(path, []byte(src), 0o600); err != nil {
		t.Fatal(err)
	}
	prog, err := Analyze(path)
	if err != nil {
		t.Fatalf("the front end rejects the program: %v", err)
	}
	res, _, err := GenerateIR(prog)
	if err != nil {
		t.Fatalf("the program does not lower: %v", err)
	}
	keys := map[string]string{}
	for _, rule := range res.SubtypeRules {
		if rule.Key == "" {
			t.Errorf("the rule site of %s has no key", rule.Type)
		}
		keys[rule.Type] = rule.Key
	}
	for _, name := range []string{"Wee", "Loud", "Pct", "Span", "Tight", "Many", "Short"} {
		if keys[name] == "" {
			t.Errorf("no rule site for %s; the fixture is wrong", name)
		}
	}
	steps := 0
	for _, site := range res.Subtypes {
		for _, step := range site.Steps {
			steps++
			owner, _, _ := strings.Cut(step.Type, "<")
			if want, declared := keys[owner]; declared && step.Key != want {
				t.Errorf("the step %s of the literal %s has the key %q, its declaration %q", step.Type, site.Text, step.Key, want)
			}
		}
	}
	if steps < 7 {
		t.Fatalf("the literals have %d steps; the fixture is wrong", steps)
	}
}
