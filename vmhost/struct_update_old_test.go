package vmhost_test

import "testing"

// `old` at a field of the literal patch of a `Struct.update` call is the
// value the field holds, as in a literal update: positionally, by name,
// as a pipe stage, nested, in a lambda, and in a patch inside a patch. The
// original is evaluated once however many `old`s read it.
func TestStructUpdate_OldInAPatchRuns(t *testing.T) {
	got := runSourceOutput(t, `import std::io

struct Address
    street: String
    city:   String
end

struct Person
    name:    String
    visits:  Int
    address: Address
    greet:   (String) -> String
end

fn load() -> Person
    io.print("load")
    Person{name: " Ada ", visits: 2, address: Address{street: "Main", city: "Bath"}, greet: fn s -> "hi " + s}
end

fn main()
    a = Struct.update(load(), {visits: old + 1, name: String.trim(old)})
    io.print("${a.name} ${a.visits}")
    b = Struct.update(updates: {visits: old * 10}, original: a)
    io.print(b.visits)
    c = a |> Struct.update({address: {.., street: old + " St"}, visits: old - 1})
    io.print("${c.address.street} ${c.visits}")
    d = Struct.update(a, {greet: fn s -> old(s) + "!", name: Some("?") |> Option.map(fn q -> old + q) |> Option.with_default("")})
    io.print("${d.greet("x")} ${d.name}")
    e = Struct.update(a, {address: Struct.update(old, {city: old + "!"})})
    io.print(e.address.city)
end
`)
	want := "load\nAda 3\n30\nMain St 2\nhi x! Ada?\nBath!\n"
	if got != want {
		t.Fatalf("output %q, want %q", got, want)
	}
}
