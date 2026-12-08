package vmhost_test

import "testing"

// Two generic types whose inherent blocks each name a larger instance of
// the other run: `Box<Int>`'s `wrap` names `Wrap<Box<Int>>`, whose block's
// `box` names `Box<Wrap<Box<Int>>>`, and so on. A block function that names
// a generic type at an argument wrapping a type parameter is withheld from
// its block and built when a call names it (expansiveImplItem), so the
// instances stop where the calls do. The first line is the program the gap
// was pinned by; the second calls through both blocks, and the third
// through a block that doubles its argument in a tuple.
func TestExpansiveImpl_BlocksThatNameEachOthersLargerInstanceRun(t *testing.T) {
	out := runOutput(t, `import std::io

struct Box<T>
    t: T
end

struct Wrap<T>
    w: T
end

impl Box<T>
    fn wrap(b: Box<T>) -> Wrap<Box<T>>
        Wrap{w: b}
    end

    fn pair(b: Box<T>) -> Wrap<(T, T)>
        Wrap{w: (b.t, b.t)}
    end
end

impl Wrap<T>
    fn box(w: Wrap<T>) -> Box<Wrap<T>>
        Box{t: w}
    end
end

fn main()
    io.print(Box.wrap(Box{t: 1}).w.t)
    io.print(Wrap.box(Box.wrap(Box{t: 2})).t.w.t)
    io.print(Box.pair(Box{t: 3}).w)
end
`)
	if want := "1\n2\n(3, 3)\n"; out != want {
		t.Fatalf("output %q, want %q", out, want)
	}
}
