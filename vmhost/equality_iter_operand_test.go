package vmhost_test

import "testing"

// A List compared with an Iter's elements, collected as the checker's fix
// writes it, runs on either side of `==` and `!=`, and so does a List
// against a List literal.
func TestRun_AListComparesWithACollectedIter(t *testing.T) {
	out := runSourceOutput(t, `fn double(n: Int) -> Int
    n * 2
end

fn main()
    list = [2, 4]
    dbg list == Iter.to_list(Iter.map([1, 2], double))
    dbg Iter.to_list(Iter.map([1, 2], double)) == list
    dbg list != Iter.to_list(Iter.map([1, 3], double))
    dbg (1, list) == (1, Iter.to_list(Iter.map([1, 2], double)))
    dbg list == [2, 4]
end
`)
	want := `dbg line 7: list == Iter.to_list(Iter.map([1, 2], double)) = True
dbg line 8: Iter.to_list(Iter.map([1, 2], double)) == list = True
dbg line 9: list != Iter.to_list(Iter.map([1, 3], double)) = True
dbg line 10: (1, list) == (1, Iter.to_list(Iter.map([1, 2], double))) = True
dbg line 11: list == [2, 4] = True
`
	if out != want {
		t.Errorf("output:\n%s\nwant:\n%s", out, want)
	}
}
