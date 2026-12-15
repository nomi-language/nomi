package vmhost_test

import "testing"

// A generic struct's literal whose type argument only its position gives,
// with a field whose value takes its type from the field (`None` under
// `Option<(T) -> Int>` or `Option<List<T>>`), runs at the instance it
// builds, in each position that gives the argument.
func TestRun_AStructLiteralsFieldTakesTheInstanceBuilt(t *testing.T) {
	out := runSourceOutput(t, `struct Back<T>
    give: Option<(T) -> Int>
end

enum Msg
    Ask(Back<Msg>)
    Stop
end

struct B<T>
    v: Option<List<T>>
end

struct Outer<T>
    inner: B<T>
end

fn score(m: Msg) -> Int
    if m is .Stop then 1 else 2
end

fn ask(m: Msg) -> Int
    case m
        .Ask(Back{give: Some(give)}) -> give(m)
        _                            -> 0
    end
end

fn silent() -> Back<Msg>
    Back{give: None}
end

fn size<T>(b: B<T>) -> Int
    case b.v
        Some(items) -> List.length(items)
        None        -> -1
    end
end

fn main()
    dbg ask(Msg.Ask(Back{give: Some(score)}))
    dbg ask(Msg.Ask(silent()))
    bound: B<String> = B{v: None}
    dbg size(bound)
    items: List<B<Int>> = [B{v: None}, B{v: Some([1, 2])}]
    sizes = items |> Iter.map(&size(&1)) |> Iter.to_list()
    dbg sizes
    nested: Outer<Int> = Outer{inner: B{v: None}}
    dbg size(nested.inner)
end
`)
	want := `dbg line 41: ask(Msg.Ask(Back{give: Some(score)})) = 2
dbg line 42: ask(Msg.Ask(silent())) = 0
dbg line 44: size(bound) = -1
dbg line 47: sizes = [-1, 2]
dbg line 49: size(nested.inner) = -1
`
	if out != want {
		t.Errorf("output:\n%s\nwant:\n%s", out, want)
	}
}
