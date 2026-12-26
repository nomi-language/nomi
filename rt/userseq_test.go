package rt

import "testing"

// heedless is a UserSeq over a walk of 1..n that ignores its yield's answers
// and reports that it ran to its end.
func heedless(n int64) Seq[int64] {
	return UserSeq[int64](n, func(fr *Frame, n int64, yield func(fr *Frame, item int64) bool) bool {
		for i := int64(1); i <= n; i++ {
			yield(fr, i)
		}
		return true
	})
}

// TestUserSeqStopsWhereTheConsumerDid holds the guard: a walk that keeps going
// after its consumer answered false reaches the consumer no more, is told false
// from then on, and answers false, and a second walk of the source starts
// afresh.
func TestUserSeqStopsWhereTheConsumerDid(t *testing.T) {
	fr := NewFrame(nil)
	src := heedless(5)
	for range 2 {
		var got []int64
		ended := src.Run(fr, func(_ *Frame, item int64) bool {
			got = append(got, item)
			return item < 2
		})
		if len(got) != 2 || got[0] != 1 || got[1] != 2 {
			t.Errorf("the consumer was handed %v, want [1 2]", got)
		}
		if ended {
			t.Error("a stopped walk answered that it ran to its end")
		}
	}

	var answers []bool
	told := UserSeq[int64](0, func(fr *Frame, _ int64, yield func(fr *Frame, item int64) bool) bool {
		for i := int64(1); i <= 4; i++ {
			answers = append(answers, yield(fr, i))
		}
		return true
	})
	told.Run(fr, func(_ *Frame, item int64) bool { return item != 2 })
	if want := []bool{true, false, false, false}; len(answers) != len(want) {
		t.Errorf("the walk was answered %v, want %v", answers, want)
	} else {
		for i := range want {
			if answers[i] != want[i] {
				t.Errorf("the walk was answered %v, want %v", answers, want)
				break
			}
		}
	}

	count := 0
	if !src.Run(fr, func(*Frame, int64) bool { count++; return true }) || count != 5 {
		t.Errorf("a walk nobody stopped handed over %d elements, want all 5, and must answer true", count)
	}
}

// TestUserSeqAllocatesPerWalkOnly holds what the guard costs: a walk allocates
// the same however many elements it hands over.
func TestUserSeqAllocatesPerWalkOnly(t *testing.T) {
	fr := NewFrame(nil)
	allocs := func(n int64) float64 {
		src := heedless(n)
		total := int64(0)
		add := func(_ *Frame, item int64) bool { total += item; return true }
		return testing.AllocsPerRun(100, func() { src.Run(fr, add) })
	}
	one, many := allocs(1), allocs(1000)
	if one != many {
		t.Errorf("a walk of 1 element allocates %v and one of 1000 allocates %v", one, many)
	}
	if one > 2 {
		t.Errorf("a walk allocates %v, want at most the guard's closure and its flag", one)
	}
}
