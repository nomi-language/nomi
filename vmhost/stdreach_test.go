package vmhost_test

import "testing"

// Programs that reach std bodies the stdlib lowering must not decline, and
// the equality and hashing rules for keys. Each runs on the VM and prints
// what the language says it prints.
func TestRun_ReachableStdBodiesRun(t *testing.T) {
	cases := []struct {
		name, src, want string
	}{
		{"Redirects' Debug and its defaulted variant", `import std::io
import std::http.{Redirects}

fn main()
  a: Redirects = Redirects.Follow{}
  b: Redirects = Redirects.Follow{max: 3}
  io.inspect(a)
  io.print(Debug.inspect(b))
end
`, "Follow{max: 10}\nFollow{max: 3}\n"},
		{"Range.from and Range.naturals as function values", `import std::io

fn main()
  f: (Int) -> ClosedRange<Int> = Range.from
  io.inspect(f(2))
  [1, 2] |> Iter.map(Range.from) |> Iter.to_list() |> io.inspect()
  g = Range.naturals
  g() |> Iter.take(2) |> Iter.to_list() |> io.inspect()
end
`, "2..\n[1.., 2..]\n[0, 1]\n"},
		{"Bytes.hash and a Set of Bytes", `import std::io

fn main()
  a = String.to_bytes("ab")
  io.print(Hashable.hash(a) == Hashable.hash(String.to_bytes("ab")))
  io.print(Hashable.hash(a) == Hashable.hash(String.to_bytes("ba")))
  io.print(Set.size(Set[a, String.to_bytes("ab")]))
end
`, "True\nFalse\n1\n"},
		{"OffsetDateTime keys by instant", `import std::io
import std::calendar.{OffsetDateTime}

fn main()
  a = OffsetDateTime"2024-01-01T12:00:00+00:00"
  b = OffsetDateTime"2024-01-01T13:00:00+01:00"
  io.print(a == b)
  io.print(Set.size(Set[a, b]))
  io.print(Map.get({a => 1}, b))
end
`, "True\n1\nSome(1)\n"},
		{"Decimal sorts and fills a Vector", `import std::io

fn main()
  io.inspect(Iter.sort([2.50d, 1.5d, 10d]))
  io.inspect(Vector.get(Vector[1.5d, 2.5d], 1))
end
`, "[1.5d, 2.50d, 10d]\nSome(2.5d)\n"},
		{"Hashable.hash on a tuple is the hash its Map key takes", `import std::io

struct H
  k: Int
  note: String
end

impl Hashable for H
  fn hash(h: H) -> Int
    h.k * 1000
  end
end

enum E
  Pair (Int, Int)
end

derive Hashable for E

fn main()
  io.print(Hashable.hash((1, 2)) == Hashable.hash((1, 2)))
  io.print(Hashable.hash((1, 2)) == Hashable.hash((2, 1)))
  io.print(Hashable.hash((H{k: 2, note: "x"}, 3)) == Hashable.hash((H{k: 2, note: "y"}, 3)))
  io.print(Hashable.hash(E.Pair((1, 2))) == Hashable.hash(E.Pair((1, 2))))
  io.print(Map.get({(H{k: 2, note: "x"}, 3) => "found"}, (H{k: 2, note: "x"}, 3)))
end
`, "True\nFalse\nTrue\nTrue\nSome(found)\n"},
		{"a struct-shaped variant's positional binding is its record", `import std::io

enum Wrap
  One {y: Int}
  Two {a: Int, b: String}
  Zero
end

fn main()
  for_each = [Wrap.One({y: 1}), Wrap.Two({a: 2, b: "s"}), Wrap.Zero]
  for_each |> Iter.each(fn w -> case w
    .One(p) -> io.inspect(p)
    .Two(q) -> io.print(q == {a: 2, b: "s"})
    .Zero -> io.print("zero")
  end)
end
`, "{y: 1}\nTrue\nzero\n"},
		{"a tuple slot of a hand-written Equatable compares through it", `import std::io

struct Tag
  name: String
  note: String
end

impl Equatable for Tag
  fn equal?(a: Tag, b: Tag) -> Bool
    a.name == b.name
  end
end

fn main()
  io.print((Tag{name: "x", note: "1"}, 1) == (Tag{name: "x", note: "2"}, 1))
  io.print(Some(Tag{name: "x", note: "1"}) == Some(Tag{name: "x", note: "2"}))
  io.print([Tag{name: "x", note: "1"}] == [Tag{name: "x", note: "2"}])
end
`, "True\nTrue\nTrue\n"},
		// An interface value may hold a type that could be no key itself, so
		// all its values hash alike and `equal?` tells them apart.
		{"a hand-written Equatable with no Hashable, held as an interface value, keys by equal", `import std::io

struct Loose
  name: String
  note: String
end

impl Equatable for Loose
  fn equal?(a: Loose, b: Loose) -> Bool
    a.name == b.name
  end
end

interface Named
  fn name(x: self) -> String
end

impl Named for Loose
  fn name(x: Loose) -> String
    x.name
  end
end

fn named(name: String, note: String) -> Named
  Loose{name:, note:}
end

fn main()
  s = Set[named("x", "1"), named("x", "2"), named("y", "3")]
  io.print(Set.size(s))
  io.print(Map.get({named("y", "a") => 7}, named("y", "b")))
end
`, "2\nSome(7)\n"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			out, err := runVM(t, c.src)
			if err != nil || out != c.want {
				t.Fatalf("output %q, error %v; want %q", out, err, c.want)
			}
		})
	}
}
