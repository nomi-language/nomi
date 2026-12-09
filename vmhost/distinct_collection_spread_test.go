package vmhost_test

import "testing"

// A `type` over a list, vector, set or map built by its named literal with
// spreads, by a spread of a value of the type itself, named and where the
// type is expected, and at a field of an update, runs as the unnamed
// literal where the type is expected does: `Ids[..xs, 3]` is `ids: Ids =
// [..xs, 3]`, and `Ids[..ids, 3]` holds the elements of ids and then 3.
func TestDistinctCollectionSpread_BuildsEachWay(t *testing.T) {
	got := runSourceOutput(t, `import std::io

type Ids List<Int> end
type Path Vector<Int> end
type Tags Set<String> end
type Scores Map<String, Int> end
type Bag<T> List<T> end
subtype Few Ids
    when fn Ids(xs) -> List.length(xs) < 5
end

struct Config
    ids: Ids
    scores: Scores
end

fn main()
    xs = [1, 2]
    a = Ids[..xs, 3]
    b = Ids[0, ..a, ..xs]
    c: Ids = [..a, 9]
    few: Few = Ids[4]
    d = Ids[..a, ..few]
    Ids(la) = a
    Ids(lb) = b
    Ids(lc) = c
    Ids(ld) = d
    io.print("${la} ${lb} ${lc} ${ld}")
    v = Vector[1, 2]
    p = Path[..v, 3]
    q = Path[0, ..p]
    r: Path = [..q, 7]
    Path(vp) = p
    Path(vq) = q
    Path(vr) = r
    io.print("${vp} ${vq} ${vr}")
    s = Set["a"]
    t = Tags[..s, "b"]
    u = Tags["c", ..t]
    w: Tags = [..u, "d"]
    Tags(st) = t
    Tags(su) = u
    Tags(sw) = w
    io.print("${st} ${su} ${sw}")
    m = {"a" => 1}
    sc = Scores{..m, "b" => 2}
    sc2 = Scores{..sc, "c" => 3}
    sc3: Scores = {..sc2, "d" => 4}
    sc4 = Scores{"z" => 0, ..sc, ..m}
    Scores(m1) = sc
    Scores(m2) = sc2
    Scores(m3) = sc3
    Scores(m4) = sc4
    io.print("${m1} ${m2} ${m3} ${m4}")
    g = Bag[..xs, 3]
    h = Bag[..g, 4]
    Bag(lg) = g
    Bag(lh) = h
    io.print("${lg} ${lh}")
    cfg = Config{ids: a, scores: sc}
    cfg2 = {..cfg, ids: [.., 4], scores: {.., "e" => 5}}
    Ids(li) = cfg2.ids
    Scores(ms) = cfg2.scores
    io.print("${li} ${ms}")
end
`)
	const want = "[1, 2, 3] [0, 1, 2, 3, 1, 2] [1, 2, 3, 9] [1, 2, 3, 4]\n" +
		"Vector[1, 2, 3] Vector[0, 1, 2, 3] Vector[0, 1, 2, 3, 7]\n" +
		"Set[a, b] Set[c, a, b] Set[c, a, b, d]\n" +
		"{a => 1, b => 2} {a => 1, b => 2, c => 3} {a => 1, b => 2, c => 3, d => 4} {z => 0, a => 1, b => 2}\n" +
		"[1, 2, 3] [1, 2, 3, 4]\n" +
		"[1, 2, 3, 4] {a => 1, b => 2, e => 5}\n"
	if got != want {
		t.Fatalf("output %q, want %q", got, want)
	}
}
