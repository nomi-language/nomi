package vmhost_test

import "testing"

// Spec §4 *Narrowing*: a `case` arm's pattern narrows the case's subject
// as the check it makes would, a later arm has what the earlier unguarded
// arms' not matching proves, and a name `P as name` binds has what P
// proves. A narrowed value is its base at run time, so each program here
// runs as written: the subject or the name is read where a std non-empty
// or numeric subtype is expected, with no `option_from`.
func TestNarrowing_CasePatternsRun(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"a check, a pattern and the arm after []", `import std::io

fn by_check(words: List<String>) -> String
    if words == [] then "" else NonEmptyList.max_by(words, String.length)
end

fn by_pattern(words: List<String>) -> String
    case words
        []      -> ""
        [_, ..] -> NonEmptyList.max_by(words, String.length)
    end
end

fn by_wildcard(words: List<String>) -> String
    case words
        [] -> ""
        _  -> NonEmptyList.max_by(words, String.length)
    end
end

fn main()
    words = String.words("a bcd ef")
    io.print(by_check(words))
    io.print(by_pattern(words))
    io.print(by_wildcard(words))
    io.print("[${by_check([])}${by_pattern([])}${by_wildcard([])}]")
end
`, "bcd\nbcd\nbcd\n[]\n"},
		{"each collection", `import std::io

fn list_forms(xs: List<Int>) -> Int
    case xs
        []         -> 0
        [only]     -> NonEmptyList.first(xs) + only
        [1, .., 9] -> NonEmptyList.max(xs)
        [.., last] -> NonEmptyList.first(xs) * last
    end
end

fn list_rest(xs: List<Int>) -> Int
    case xs
        [first, ..rest] as all -> NonEmptyList.max(xs) + first + Iter.count(rest) + Iter.count(all)
        _                      -> -1
    end
end

fn vector_forms(v: Vector<Int>) -> Int
    case v
        []                -> 0
        [first, .., last] -> NonEmptyVector.first(v) + first + last
        _                 -> NonEmptyVector.first(v)
    end
end

fn set_forms(s: Set<String>) -> Int
    case s
        ["admin", ..] -> NonEmptySet.size(s)
        []            -> 0
        _             -> NonEmptySet.size(s) * 10
    end
end

fn map_forms(m: Map<String, Int>) -> Int
    case m
        {"port" => p} -> NonEmptyMap.size(m) + p
        _             -> 0
    end
end

fn main()
    io.print("${list_forms([])} ${list_forms([4])} ${list_forms([1, 5, 9])} ${list_forms([2, 3])}")
    io.print("${list_rest([7, 8, 9])} ${list_rest([])}")
    io.print("${vector_forms([])} ${vector_forms([5])} ${vector_forms([1, 2, 3])}")
    io.print("${set_forms(["admin", "dev"])} ${set_forms([])} ${set_forms(["dev"])}")
    io.print("${map_forms({"port" => 80, "debug" => 1})} ${map_forms({})}")
end
`, "0 8 9 6\n21 -1\n0 5 5\n2 0 10\n82 0\n"},
		{"strings and numbers", `import std::io

subtype Small NonNegativeInt
    when fn n -> n < 10
end

fn initial(s: NonEmptyString) -> String
    String.take(s, 1)
end

fn string_forms(s: String) -> String
    case s
        ""             -> "empty"
        "/users/" + id -> "${initial(s)} ${id}"
        "yes" or "y"   -> "yes"
        _              -> initial(s)
    end
end

fn literal(s: String) -> String
    case s
        "nomi" -> initial(s)
        _      -> "?"
    end
end

fn share(total: Int, parts: Int) -> Option<Int>
    case parts
        0 -> None
        _ -> Some(total / parts)
    end
end

fn power(n: Int) -> Int
    case n
        3            -> Int.pow(2, n)
        0 or -1      -> 0
        _ when n > 0 -> Int.pow(10, n)
        _            -> 100 / n
    end
end

fn inverse(d: Decimal) -> Decimal
    case d
        0d -> 0d
        _  -> Decimal.divide(1d, d)
    end
end

fn stars(count: NonNegativeInt) -> List<String>
    case count
        0 -> []
        _ -> Iter.map(1..=count, fn i -> String.repeat("*", Int.modulo(i, count))) |> Iter.to_list()
    end
end

fn small(s: Small) -> Int
    case s
        0 -> 0
        _ -> 100 / s
    end
end

fn main()
    io.print("${string_forms("")} ${string_forms("/users/7")} ${string_forms("y")} ${string_forms("no")}")
    io.print("${literal("nomi")} ${literal("other")}")
    io.print("${share(17, 4)} ${share(17, 0)}")
    io.print("${power(3)} ${power(0)} ${power(2)} ${power(-4)}")
    io.print("${inverse(4d)} ${inverse(0d)}")
    io.print("${stars(0)} ${stars(3)}")
    io.print("${small(Small(4))} ${small(Small(0))}")
end
`, "empty / 7 yes n\nn ?\nSome(4) None\n8 0 100 -25\n0.25 0\n[] [*, **, ]\n25 0\n"},
		{"an as name", `import std::io

fn lookup(key: String) -> Option<List<String>>
    if key == "" then None else Some(String.words(key))
end

fn longest(key: String) -> String
    case lookup(key)
        Some([_, ..] as words) -> NonEmptyList.max_by(words, String.length)
        _                      -> ""
    end
end

fn first(words: List<String>) -> String
    case words
        [_, ..] as all -> NonEmptyList.first(all) + NonEmptyList.first(words)
        []             -> ""
    end
end

fn halves(n: Int) -> Int
    case n
        0           -> 0
        1 or 2 as k -> 10 / k
        _           -> 1
    end
end

fn parts(pair: (Vector<Int>, Option<Int>)) -> Int
    case pair
        ([_, ..] as v, Some(0 as zero))  -> NonEmptyVector.first(v) + Int.pow(2, zero)
        ([_, ..] as v, Some(3 as three)) -> NonEmptyVector.first(v) / three
        _                                -> -1
    end
end

fn head(xs: List<Int>) -> Int
    [_, ..] as all = xs else return 0
    NonEmptyList.first(all)
end

fn initial(path: String) -> String
    if "/u/" + _id as whole = path then String.take(whole, 1) else "?"
end

fn main()
    io.print("${longest("a bcd ef")}[${longest("")}]")
    io.print("${first(["x", "y"])}[${first([])}]")
    io.print("${halves(0)} ${halves(2)} ${halves(7)}")
    io.print("${parts(([9], Some(0)))} ${parts(([9], Some(3)))} ${parts(([], None))}")
    io.print("${head([9, 8])} ${head([])}")
    io.print("${initial("/u/7")} ${initial("x")}")
end
`, "bcd[]\nxx[]\n0 5 1\n10 3 -1\n9 0\n/ ?\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := runSourceOutput(t, tc.src); got != tc.want {
				t.Fatalf("output:\n%s\nwant:\n%s", got, tc.want)
			}
		})
	}
}
