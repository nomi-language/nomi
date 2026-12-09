package analysis_test

import "testing"

// A binding of a user's subtype of a List, Vector, Set, Map or String
// narrows as one of a number does (spec §4 *Narrowing*): it keeps its type
// and gains that it holds something, so it passes where the std non-empty
// subtype of its base is expected and still where its own type is. Each
// body is holdsSource's.

const holdsDecls = `subtype Short List<Int>
    when fn xs -> Iter.count(xs) < 4
end

subtype Lower String
    when fn s -> String.lowercase(s) == s
end

subtype Few<T> Vector<T>
    when fn v -> Vector.length(v) < 4
end

subtype Tags Set<String>
    when fn s -> Set.size(s) < 9
end

subtype Scores Map<String, Int>
    when fn m -> Map.size(m) < 9
end

subtype Pair NonEmptyList<Int>
    when fn xs -> List.length(xs) == 2
end

fn ne_list(NonEmptyList<Int>) -> Int
    1
end

fn ne_string(NonEmptyString) -> Int
    1
end

fn ne_vector(NonEmptyVector<String>) -> Int
    1
end

fn ne_set(NonEmptySet<String>) -> Int
    1
end

fn ne_map(NonEmptyMap<String, Int>) -> Int
    1
end

fn short(Short) -> Int
    1
end

fn short_and(NonEmptyList<Int> and Short) -> Int
    1
end

fn pos(PositiveInt) -> Int
    1
end

`

// holdsSource is holdsDecls and one function body over the parameters s:
// Short, low: Lower, few: Few<String>, tags: Tags, scores: Scores and pair:
// Pair, returning an Int.
func holdsSource(body string) string {
	return holdsDecls + "fn f(s: Short, low: Lower, few: Few<String>, tags: Tags, scores: Scores, pair: Pair) -> Int\n" + body + "\nend\n"
}

// Each check and pattern that proves a List holds something proves it of a
// user's subtype of one, in every region, and the binding keeps its type.
func TestNarrowing_AUsersCollectionSubtypeHoldsSomething(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"an early return on an empty list", "    if s == [] then return 0\n    ne_list(s)"},
		{"unequal to []", "    if s != [] then ne_list(s) else 0"},
		{"Iter.empty?", "    if Iter.empty?(s) then 0 else ne_list(s)"},
		{"a piped emptiness test", "    if s |> Iter.empty?() then 0 else ne_list(s)"},
		{"equal to a literal with an element", "    if s == [1, 2] then ne_list(s) else 0"},
		{"a case arm", "    case s\n        []      -> 0\n        [_, ..] -> ne_list(s)\n    end"},
		{"an arm after []", "    case s\n        [] -> 0\n        _  -> ne_list(s)\n    end"},
		{"a pattern if", "    if [_, ..] = s then ne_list(s) else 0"},
		{"past a binding with else", "    [first, ..] = s else return 0\n    ne_list(s) + first"},
		{"an is test", "    if s is [] then return 0\n    ne_list(s)"},
		{"it keeps its type", "    if s == [] then return 0\n    ne_list(s) + short(s)"},
		{"it is both", "    if s == [] then return 0\n    short_and(s)"},
		{"its length is positive", "    if s == [] then return 0\n    pos(List.length(s))"},
		{"a binding of it holds something", "    if s == [] then return 0\n    t = s\n    ne_list(t) + short(t)"},
		{"a spread of it holds something", "    if s == [] then return 0\n    ne_list([..s])"},
		{"an as name", "    case s\n        [_, ..] as all -> ne_list(all) + short(all)\n        _              -> 0\n    end"},
		{"a String", "    if low == \"\" then return 0\n    ne_string(low)"},
		{"a String equal to a literal with text", "    if low == \"abc\" then ne_string(low) else 0"},
		{"a generic subtype of a Vector", "    if few == [] then return 0\n    ne_vector(few)"},
		{"a Set", "    if Iter.empty?(tags) then return 0\n    ne_set(tags)"},
		{"a Map", "    if scores == {} then return 0\n    ne_map(scores)"},
		{"a Map pattern with a key", "    if {\"a\" => _} = scores then ne_map(scores) else 0"},
		{"a subtype below a std non-empty one needs no check", "    ne_list(pair)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, holdsSource(tc.body))
		})
	}
}

// With no check, or one that proves nothing, the binding is only its own
// type.
func TestNarrowing_AUsersCollectionSubtypeUncheckedIsOnlyItself(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"no check", "    ne_list(s)", "expected NonEmptyList<Int>, got Short"},
		{"where it is empty", "    if s == [] then ne_list(s) else 0", "expected NonEmptyList<Int>, got Short"},
		{"past the if", "    k = if s == [] then 0 else ne_list(s)\n    k + ne_list(s)", "expected NonEmptyList<Int>, got Short"},
		{"the else of a list of two", "    if [_, _] = s then 0 else ne_list(s)", "expected NonEmptyList<Int>, got Short"},
		{"a String with no check", "    ne_string(low)", "expected NonEmptyString, got Lower"},
		{"another collection's non-empty subtype", "    if few == [] then return 0\n    ne_list(few)", "expected NonEmptyList<Int>, got Few<String>"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(holdsSource(tc.body))
			expectOnlyError(t, errs, tc.want)
		})
	}
}
