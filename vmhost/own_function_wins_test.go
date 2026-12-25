package vmhost_test

import "testing"

// ownFunctionImpls gives String and Money impls whose functions share a name
// with one the type declares itself: `uppercase` through two interfaces,
// `repeat` through a generic interface at two type arguments, and Money's
// `add` through the operator's interface. List's impl calls its sibling bare.
const ownFunctionImpls = `import std::money.Money

pub interface Shouty
    fn uppercase(value: self) -> String
end

pub interface Sized
    fn length(value: self) -> Int
    fn both(value: self) -> String
end

pub interface Loud
    fn uppercase(value: self) -> String
end

pub interface Again<T>
    fn repeat(value: self, by: T) -> String
end

pub struct Fee
    amount: Decimal
end

impl Shouty for String
    fn uppercase(_s: String) -> String
        "shouty"
    end
end

impl Sized for List<Int>
    fn length(_xs: List<Int>) -> Int
        99
    end

    fn both(xs: List<Int>) -> String
        "${length(xs)} ${xs |> length()} ${List.length(xs)}"
    end
end

impl Loud for String
    fn uppercase(_s: String) -> String
        "loud"
    end
end

impl Again<Int> for String
    fn repeat(_s: String, by: Int) -> String
        "int ${by}"
    end
end

impl Again<Bool> for String
    fn repeat(_s: String, by: Bool) -> String
        "bool ${by}"
    end
end

impl Add<Fee, Money> for Money
    fn add(lhs: Money, rhs: Fee) -> Money
        {..lhs, amount: old + rhs.amount}
    end
end

pub fn through_interface<T>(x: T) -> String where T: Shouty
    Shouty.uppercase(x)
end

pub fn through_parameter<T>(x: T) -> String where T: Shouty
    T.uppercase(x)
end
`

const ownFunctionMain = `
fn main()
    io.print(String.uppercase("abc"))
    "abc" |> String.uppercase() |> io.print()
    f = String.uppercase
    io.print(f("abc"))
    io.print(Shouty.uppercase("abc"))
    io.print(Loud.uppercase("abc"))
    io.print(through_interface("abc"))
    io.print(through_parameter("abc"))
    io.print(List.both([1, 2]))
    io.inspect(List.length(["a"]))
    io.inspect(Sized.length([1, 2]))
    io.print(String.repeat("ab", 2))
    io.print(Again.repeat("ab", 2))
    io.print(Again.repeat("ab", True))
    price = Money"1.00 USD"
    io.inspect(Money.add(price, price) == Ok(Money"2.00 USD"))
    io.inspect(price |> Money.add(price) == Ok(Money"2.00 USD"))
    io.inspect(price + Fee{amount: 3d} == Money"4.00 USD")
    io.inspect(Decimal.divide(10d, 4d))
    io.inspect(10d |> Decimal.divide(4d))
    io.inspect(Decimal.divide(10d, 3d, 2, .HalfEven))
    bytes = String.to_bytes("hi")
    io.inspect(Bytes.to_string(bytes))
    io.print(Display.to_string(bytes))
end
`

// A type's own function runs for `Type.name(...)` whatever impls a program
// writes, in the impls' file and in one that imports them, and an impl's
// runs through its interface, through a bound and as a bare sibling in its
// block. Std's own pairs, `Decimal.divide` and `Bytes.to_string`, follow the
// same rule: `Decimal.divide` with two arguments is Divide's, since the
// type's own takes four.
func TestTypeMethod_ATypesOwnFunctionRunsBesideAnImpls(t *testing.T) {
	const want = "ABC\nABC\nABC\nshouty\nloud\nshouty\nshouty\n99 99 2\n1\n99\n" +
		"abab\nint 2\nbool True\nTrue\nTrue\nTrue\n2.5d\n2.5d\n3.33d\nOk(\"hi\")\nBytes(2)\n"
	for name, files := range map[string]map[string]string{
		"one file": {"main.nomi": "import std::io\n" + ownFunctionImpls + ownFunctionMain},
		"the impls imported": {
			"impls.nomi": ownFunctionImpls,
			"main.nomi": "import\n    std::io\n    std::money.Money\n" +
				"    impls.{Again, Fee, Loud, Shouty, Sized, through_interface, through_parameter}\nend\n" + ownFunctionMain,
		},
	} {
		t.Run(name, func(t *testing.T) {
			if got := runModule(t, files); got != want {
				t.Errorf("printed\n%s\nwant\n%s", got, want)
			}
		})
	}
}
