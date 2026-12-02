package irbuild

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/nomi-language/nomi/internal/ir"
)

// An Int literal the checker typed as a Byte runs as a Byte in every
// position: a binding, a list, a field, a result, an argument, an operand,
// and a literal pattern at the top of a case, in a payload and in a tuple.
func TestIRBytes_Literals(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
struct Header
 tag: Byte
 length: Int
end
fn marker() -> Byte
    0xFF
end
fn name(b: Byte) -> String
 case b
  0x00 -> "nul"
  0x7F -> "del"
  _ -> "other"
 end
end
fn main()
 b: Byte = 0x81
 bytes: List<Byte> = [0x81, 0x00, 10]
 header = Header{tag: 7, length: 300}
 io.inspect(b)
 io.inspect(bytes)
 io.inspect(header)
 io.inspect(marker())
 io.inspect(name(0x7F))
 io.inspect(name(b))
 io.inspect(b == 0x81)
 io.inspect(0x80 == b)
 io.inspect(b &&& 0x7F)
 io.inspect(0x0F ||| b)
 io.inspect(bytes == [0x81, 0x00, 0x0A])
 io.inspect(Bytes.from_list([104, 105]) |> Bytes.to_string())
 io.inspect(case Some(b)
  Some(0x81) -> "some"
  _ -> "none"
 end)
 io.inspect(case (b, 1)
  (0x81, 1) -> "pair"
  _ -> "other"
 end)
 io.inspect(bytes |> Iter.map(fn x -> x &&& 0x80) |> Iter.to_list())
end
`, "129\n[129, 0, 10]\nHeader{tag: 7, length: 300}\n255\n\"del\"\n\"other\"\nTrue\nFalse\n1\n143\nTrue\nOk(\"hi\")\n\"some\"\n\"pair\"\n[128, 0, 0]\n")
}

// The literal is a Byte constant in the IR, not an Int the VM converts.
func TestIRBytes_LiteralIsAByteConstant(t *testing.T) {
	path := filepath.Join(t.TempDir(), "main.nomi")
	src := "import std::io\nfn main()\n b: Byte = 0x81\n io.inspect(b)\nend\n"
	if err := os.WriteFile(path, []byte(src), 0600); err != nil {
		t.Fatal(err)
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatal(err)
	}
	res, _, err := GenerateIR(p)
	if err != nil {
		t.Fatal(err)
	}
	found := false
	for _, m := range res.IR {
		for _, f := range m.Funcs() {
			if f.Name() != "main" {
				continue
			}
			for i := 1; i < f.NumTemps(); i++ {
				c, ok := f.Def(ir.Temp(i)).(*ir.Const)
				if !ok {
					continue
				}
				if c.Kind() == ir.ConstInt && c.Int() == 0x81 {
					t.Errorf("main holds the literal as an Int: %s", c)
				}
				if c.Kind() == ir.ConstByte && c.Int() == 0x81 {
					found = true
					if ty := f.TempType(c.Dst()); ty != ir.ByteType {
						t.Errorf("the Byte constant's temporary is %v, want Byte", ty)
					}
				}
			}
		}
	}
	if !found {
		t.Fatal("main holds no Byte constant 0x81")
	}
}

// A number literal the checker typed as a Float or a Decimal runs as one in
// every position: a binding, a field, a result, an argument and a default,
// an element, a generic payload and an explicit type argument, a branch, an
// arm pattern, an operand on either side (a divisor the impl takes as a
// NonZero subtype among them), arithmetic of literals alone where a Float or
// a Decimal is expected, a generic call in either argument order, and a
// subtype's literal. A Decimal keeps the scale its text writes. With nothing
// expected the literals are Ints and Floats.
func TestIRNumberLiterals_TakeTheTypeTheirPositionExpects(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
struct Price
 amount: Decimal
 weight: Float
end
fn half() -> Float
 7 / 2
end
fn scale(x: Float, by: Float = 2) -> Float
 x * by
end
fn same<T>(a: T) -> T
 a
end
fn pick<T>(_a: T, b: T) -> T
 b
end
fn kind(x: Float) -> String
 case x
  0 -> "zero"
  _ -> "other"
 end
end
fn cents(d: Decimal) -> String
 case d
  0.25 -> "quarter"
  _ -> "other"
 end
end
fn main()
 x: Float = 2.5
 n: Decimal = 1.50d
 d: Decimal = 1.50
 w: Decimal = 4.0
 f: Float = 2
 io.inspect(d)
 io.inspect(w)
 io.inspect(f)
 io.inspect(half())
 io.inspect(scale(1.5))
 io.inspect(Price{amount: 3, weight: 1})
 io.inspect([x, 2])
 o: Option<Decimal> = Some(1)
 io.inspect(o)
 io.inspect(same<Float>(2))
 io.inspect(if x > 1 then x else 0)
 io.inspect(kind(0.0))
 io.inspect(cents(0.25d))
 io.inspect(n * 2)
 io.inspect(2 * n)
 io.inspect(n + 0.5)
 io.inspect(n / 4)
 io.inspect(x / 2)
 io.inspect(n == 1.5)
 io.inspect(n > 0)
 io.inspect(0 < x)
 g: Float = -(1 + 2) / 4
 io.inspect(g)
 h: Decimal = 7 / 2
 io.inspect(h)
 io.inspect(pick(n, 2))
 io.inspect(pick(2, n))
 p: PositiveFloat = 3
 io.inspect(p)
 io.inspect(7 / 2)
 io.inspect(2.5)
end
`, "1.50d\n4.0d\n2.0\n3.5\n3.0\nPrice{amount: 3d, weight: 1.0}\n[2.5, 2.0]\nSome(1d)\n2.0\n2.5\n\"zero\"\n\"quarter\"\n3.00d\n3.00d\n2.00d\n0.375d\n1.25\nTrue\nTrue\nTrue\n-0.75\n3.5d\n2d\n1.50d\n3.0\n3\n2.5\n")
}

// Literals of different forms with nothing expected take the type of the
// least flexible of them, through nested arithmetic, and a literal operand
// of an operator interface's function called by name takes the other
// operand's or the type argument's. Integer literals alone stay Ints.
func TestIRNumberLiterals_TakeTheTypeOfTheLiteralBesideThem(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
fn main()
 n: Decimal = 1.50d
 io.inspect(1d / 4)
 io.inspect(1 + 1.50d)
 io.inspect(0.5 + 1d)
 io.inspect((1 + 2) * 1.5d)
 io.inspect(1 + 2.5)
 io.inspect(1 == 1.0)
 io.inspect(2 < 1.5d)
 io.inspect(7 / 2)
 io.inspect(Add.add<Float>(1, 2))
 io.inspect(Divide.divide(n, 4))
 io.inspect(n |> Multiply.multiply(2))
end
`, "0.25d\n2.50d\n1.5d\n4.5d\n3.5\nTrue\nFalse\n3\n3.0\n0.375d\n3.00d\n")
}

// An integer literal where a Float is expected is a Float constant, and a
// float literal where a Decimal is expected a Decimal constant of its text,
// not an Int or a Float the VM converts.
func TestIRNumberLiterals_AreConstantsOfTheirType(t *testing.T) {
	path := filepath.Join(t.TempDir(), "main.nomi")
	src := "import std::io\nfn main()\n x: Float = 3\n d: Decimal = 1.50\n io.inspect(x)\n io.inspect(d)\nend\n"
	if err := os.WriteFile(path, []byte(src), 0600); err != nil {
		t.Fatal(err)
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatal(err)
	}
	res, _, err := GenerateIR(p)
	if err != nil {
		t.Fatal(err)
	}
	var float, decimal bool
	for _, m := range res.IR {
		for _, f := range m.Funcs() {
			if f.Name() != "main" {
				continue
			}
			for i := 1; i < f.NumTemps(); i++ {
				c, ok := f.Def(ir.Temp(i)).(*ir.Const)
				if !ok {
					continue
				}
				switch c.Kind() {
				case ir.ConstInt:
					if c.Int() == 3 {
						t.Errorf("main holds the literal 3 as an Int: %s", c)
					}
				case ir.ConstFloat:
					if c.Float() == 3 {
						float = true
					}
					if c.Float() == 1.5 {
						t.Errorf("main holds the literal 1.50 as a Float: %s", c)
					}
				case ir.ConstDecimal:
					if c.Text() == "1.50" {
						decimal = true
					}
				}
			}
		}
	}
	if !float {
		t.Error("main holds no Float constant 3")
	}
	if !decimal {
		t.Error("main holds no Decimal constant of the text 1.50")
	}
}
