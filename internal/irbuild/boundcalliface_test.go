package irbuild

import "testing"

// A bounded `T.to_string(x)` runs at a type with no owner to spell the call
// by (a tuple, in a module function and in a nested one) as the bound
// interface's call, and at another file's type whose impl this file writes
// (`impl Display for lib.Dog`), which interpolation and another file's
// generic reach too.
func TestBoundCallIface_TupleAndAnImplBesideTheCaller(t *testing.T) {
	verifyLambdaProgram(t, `import
    std::io
    lib
end

impl Display for lib.Dog
    fn to_string(d: lib.Dog) -> String
        "dog " + d.name
    end
end

fn show<T>(x: T) -> String where T: Display
    T.to_string(x)
end

fn main()
    fn txt<T>(x: T) -> String where T: Display
        T.to_string(x)
    end
    d = lib.Dog{name: "d"}
    io.print(show((1, "a")))
    io.print(txt((2, "b")))
    io.print(show(d))
    io.print(Display.to_string(d))
    io.print("${d}")
    io.print(lib.render(d))
end
`, "(1, a)\n(2, b)\ndog d\ndog d\ndog d\n<dog d>\n", map[string]string{"lib.nomi": `pub struct Dog
    name: String
end

pub fn render<T>(x: T) -> String where T: Display
    "<${x}>"
end
`})
}

// A function the bound declares, named as a value on the type parameter
// (`T.show`) or on its interface (`Show.show` at T), reaches the impl at
// each instance as its call does, entered with the checker's types: a
// program's interface at Int, at a struct and at a generic impl's
// instance inside another's, under one bound and under two, std's
// Display, and a key passed past `Iter.sort_by`'s defaulted direction.
func TestBoundCallIface_AFunctionValueOfTheBound(t *testing.T) {
	verifyTypedInstances(t, `import std::io

interface Show
    fn show(value: self) -> String
end

impl Show for Int
    fn show(n: Int) -> String
        "i${n}"
    end
end

struct Pet
    name: String
end

impl Show for Pet
    fn show(p: Pet) -> String
        "pet ${p.name}"
    end
end

impl Show for List<T> where T: Show
    fn show(xs: List<T>) -> String
        "[" + (Iter.map(xs, Show.show) |> String.join(" ")) + "]"
    end
end

fn shows<T>(xs: List<T>) -> String where T: Show
    Iter.map(xs, T.show) |> String.join(",")
end

fn both<T, U>(xs: List<T>, ys: List<U>) -> String where T: Show, U: Show
    shows(xs) + ";" + (Iter.map(ys, U.show) |> String.join(","))
end

fn texts<T>(xs: List<T>) -> String where T: Display
    Iter.map(xs, T.to_string) |> String.join(",")
end

fn by_show<T>(xs: List<T>) -> String where T: Show
    Iter.sort_by(xs, T.show) |> Iter.map(T.show) |> String.join(",")
end

fn main()
    io.print(shows([1, 2]))
    io.print(shows([Pet{name: "a"}]))
    io.print(both([3], [Pet{name: "b"}]))
    io.print(texts([4, 5]))
    io.print(by_show([Pet{name: "d"}, Pet{name: "c"}]))
    io.print(shows([[[1, 2]], [[3]]]))
end
`, "i1,i2\npet a\ni3;pet b\n4,5\npet c,pet d\n[[i1 i2]],[[i3]]\n")
}
