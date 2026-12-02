package irbuild

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/nomi-language/nomi/internal/ir"
)

// A percent literal runs as the number before its `%` divided by 100: a
// Decimal with two more places than its text, and a Float where one is
// expected, in every position and beside an operand on either side. Beside an
// integer literal both are Decimals; beside a float literal both are Floats.
func TestIRPercentLiterals_RunAsTheirValue(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
struct Tax
 rate: Float
 share: Decimal = 15%
end
fn scale(x: Float, by: Float = 150%) -> Float
 x * by
end
fn rate() -> Float
 10%
end
fn same<T>(a: T) -> T
 a
end
fn label(x: Float) -> String
 case x
  50% -> "half"
  _ -> "other"
 end
end
fn cents(d: Decimal) -> String
 case d
  -25% -> "minus a quarter"
  _ -> "other"
 end
end
fn main()
 width: Float = 10.0
 price: Decimal = 19.99d
 f: Float = 10%
 xs: List<Float> = [10%, 20%]
 o: Option<Float> = Some(5%)
 io.inspect(250%)
 io.inspect(12.5%)
 io.inspect(1_000%)
 io.inspect(-50%)
 io.inspect(200%)
 io.inspect(f)
 io.inspect(xs)
 io.inspect(o)
 io.inspect(Tax{rate: 20%})
 io.inspect(scale(2.0))
 io.inspect(rate())
 io.inspect(same<Float>(25%))
 io.inspect(if width > 100.0 then width else 25%)
 io.inspect(label(0.5))
 io.inspect(cents(-0.25d))
 io.inspect(width * 50%)
 io.inspect(50% * width)
 io.inspect(price * 15%)
 io.inspect(15% * price)
 io.inspect(2 * 50%)
 io.inspect(2.5 * 50%)
 io.inspect(2.5d * 50%)
 io.inspect(width == 1000%)
 p: PositiveFloat = 50%
 io.inspect(p)
end
`, "2.50d\n0.125d\n10.00d\n-0.50d\n2.00d\n0.1\n[0.1, 0.2]\nSome(0.05)\nTax{rate: 0.2, share: 0.15d}\n3.0\n0.1\n0.25\n0.25\n\"half\"\n\"minus a quarter\"\n5.0\n5.0\n2.9985d\n2.9985d\n1.00d\n1.250d\n1.250d\nTrue\n0.5\n")
}

// A percent literal is a constant of its type in the IR: `10%` as a Float is
// the Float nearest 0.1, the same Float the float literal `0.1` is, and as a
// Decimal the Decimal of the text 0.10.
func TestIRPercentLiterals_AreConstantsOfTheirType(t *testing.T) {
	path := filepath.Join(t.TempDir(), "main.nomi")
	src := "import std::io\nfn main()\n x: Float = 10%\n d = 10%\n io.inspect(x)\n io.inspect(d)\nend\n"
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
				case ir.ConstFloat:
					if c.Float() == 0.1 {
						float = true
					}
				case ir.ConstDecimal:
					if c.Text() == "0.10" {
						decimal = true
					}
				}
			}
		}
	}
	if !float {
		t.Error("main holds no Float constant 0.1")
	}
	if !decimal {
		t.Error("main holds no Decimal constant of the text 0.10")
	}
}
