package rt

import (
	"bufio"
	"encoding/json"
	"fmt"
	"math"
	"math/big"
	"math/rand"
	"os"
	"slices"
	"strconv"
	"strings"
	"testing"
)

// TestNumExport writes the results this package gives for Int, Decimal and
// Float operations, for the Rust engine's numbers to be held to
// (rust/nomi-num/tests/cases.rs). It runs only when NOMI_NUM_EXPORT names
// the file to write, one JSON object a line:
//
//	{"op":"int_add","args":["1","2"],"want":"3"}
//	{"op":"int_quo","args":["1","0"],"trap":"division by zero"}
//
// An Int is its base-10 text, with an L after a result held as a *BigInt, so
// the comparison covers the canonical form. A Decimal is mantissa@scale, a
// Float the hex of its bits, and None is none. A trap's text has no
// `line N: `. The cases come from a fixed seed, so two runs write one file.
func TestNumExport(t *testing.T) {
	path := os.Getenv("NOMI_NUM_EXPORT")
	if path == "" {
		t.Skip("NOMI_NUM_EXPORT names no file to write")
	}
	file, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	x := &numExport{t: t, rng: rand.New(rand.NewSource(20261227)), out: bufio.NewWriter(file), ops: map[string]int{}}
	x.encoder = json.NewEncoder(x.out)
	x.encoder.SetEscapeHTML(false)
	x.intCases()
	x.fixedWidthCases()
	x.decimalCases()
	x.decimalFaultCases()
	x.floatCases()
	if err := x.out.Flush(); err != nil {
		t.Fatal(err)
	}
	total := 0
	for _, n := range x.ops {
		total += n
	}
	if total < 20000 {
		t.Errorf("wrote %d cases, want at least 20000", total)
	}
	t.Logf("wrote %d cases of %d operations; check them with NOMI_NUM_CASES=%s cargo test --manifest-path rust/Cargo.toml -p nomi-num --test cases", total, len(x.ops), path)
}

type numExport struct {
	t       *testing.T
	rng     *rand.Rand
	out     *bufio.Writer
	encoder *json.Encoder
	ops     map[string]int
}

type numCase struct {
	Op   string   `json:"op"`
	Args []string `json:"args"`
	Want string   `json:"want"`
	Trap string   `json:"trap,omitempty"`
}

// numExportLine is the line the operator faults are asked for, whose prefix
// a case leaves out.
const numExportLine = 7

// add writes one case: what f answers, or the text it traps with.
func (x *numExport) add(op string, f func() string, args ...string) {
	c := numCase{Op: op, Args: args}
	func() {
		defer func() {
			if p := recover(); p != nil {
				fault, ok := p.(*Error)
				if !ok {
					panic(p)
				}
				c.Trap = strings.TrimPrefix(fault.Msg, linePrefix(numExportLine))
			}
		}()
		c.Want = f()
	}()
	if err := x.encoder.Encode(c); err != nil {
		x.t.Fatal(err)
	}
	x.ops[op]++
}

func intResult(v Value) string {
	if _, isBig := v.(*BigInt); isBig {
		return FormatIntValue(v) + "L"
	}
	return FormatIntValue(v)
}

func smallResult(n int64) string { return strconv.FormatInt(n, 10) }

func decimalText(d Decimal) string {
	return fmt.Sprintf("%s@%d", d.MantissaOrZero(), d.Scale)
}

func floatBits(f float64) string { return fmt.Sprintf("%016x", math.Float64bits(f)) }

func optionText[T any](o Option[T], text func(T) string) string {
	if o.Tag == TagNone {
		return "none"
	}
	return text(o.Some)
}

func intOptionText(o Option[Int]) string {
	return optionText(o, func(i Int) string { return intResult(i.Value()) })
}

// orFault is v, or a trap with the fault the operator reports.
func orFault(v Value, ok bool, fault func() error) string {
	if !ok {
		panic(fault())
	}
	return intResult(v)
}

// --- operands ------------------------------------------------------------

// intEdges are the values around each bound a representation has.
func intEdges() []*big.Int {
	var out []*big.Int
	for _, bit := range []uint{0, 7, 8, 15, 16, 31, 32, 52, 53, 54, 62, 63, 64, 65, 127, 128, 192} {
		p := new(big.Int).Lsh(big.NewInt(1), bit)
		for d := int64(-2); d <= 2; d++ {
			v := new(big.Int).Add(p, big.NewInt(d))
			out = append(out, v, new(big.Int).Neg(v))
		}
	}
	for _, digits := range []int64{1, 2, 9, 18, 19, 20, 34, 40} {
		p := pow10(digits)
		for d := int64(-1); d <= 1; d++ {
			v := new(big.Int).Add(p, big.NewInt(d))
			out = append(out, v, new(big.Int).Neg(v))
		}
	}
	return out
}

// randomBig has a random length up to bits, so small and large values come
// up alike.
func (x *numExport) randomBig(bits int) *big.Int {
	z := new(big.Int).Rand(x.rng, new(big.Int).Lsh(big.NewInt(1), uint(1+x.rng.Intn(bits))))
	if x.rng.Intn(2) == 0 {
		z.Neg(z)
	}
	return z
}

func (x *numExport) int(edges []*big.Int) Value {
	if x.rng.Intn(3) > 0 {
		return IntFromBig(edges[x.rng.Intn(len(edges))])
	}
	return IntFromBig(x.randomBig(300))
}

// decimal is a random Decimal: any length of mantissa, half of them ending
// in the digits a rounding tie or a normalization turns on.
func (x *numExport) decimal() Decimal {
	m := x.randomBig([]int{4, 12, 64, 140}[x.rng.Intn(4)])
	switch x.rng.Intn(6) {
	case 0:
		m = m.Add(m.Mul(m, bigTen), bigFive)
	case 1:
		m.Mul(m, pow10(int64(x.rng.Intn(8))))
	case 2:
		m = m.Mul(m, pow10(int64(1+x.rng.Intn(6))))
		m.Add(m, big.NewInt([]int64{1, -1, 5, 49, 50, 51}[x.rng.Intn(6)]))
	case 3:
		m = big.NewInt([]int64{0, 1, -1, 2, 5, 10, 25, 125, 1000}[x.rng.Intn(9)])
	}
	return Decimal{Mantissa: m, Scale: int32(x.rng.Intn(24) - 5)}
}

func floatEdges() []float64 {
	out := []float64{
		math.Inf(1), math.NaN(), math.MaxFloat64, math.SmallestNonzeroFloat64, 0,
		0x1p-1022, math.Nextafter(0x1p-1022, 0), 1e-4, math.Nextafter(1e-4, 0), 1e21, math.Nextafter(1e21, 0),
		1e22, 1e23, 0.1, 0.3, 0.5, 1.5, 2.5, 3.5, 1, 100, 123456789, 1.1, 2.675, 1.005, 5e-324, 1.7976931348623157e308,
		0x1p63, math.Nextafter(0x1p63, 0), 0x1p64, 0x1p53, 0x1p53 + 2, 4.35, 0.000123, 1234567890123456789,
		math.MaxFloat32, 0x1p-149, 0x1p-150, 3 * 0x1p-150, 0x1.ffffffp127, 9007199254740993, 5e20,
	}
	for _, f := range out {
		out = append(out, -f)
	}
	return out
}

// float is a random Float: an edge, any bit pattern, or one with few
// decimal digits, as a program's literals have.
func (x *numExport) float(edges []float64) float64 {
	switch x.rng.Intn(4) {
	case 0:
		return edges[x.rng.Intn(len(edges))]
	case 1:
		return math.Float64frombits(x.rng.Uint64())
	case 2:
		return float64(x.rng.Int63n(2_000_001)-1_000_000) / math.Pow10(x.rng.Intn(7))
	default:
		return math.Ldexp(float64(x.rng.Int63()-1<<62), x.rng.Intn(160)-110)
	}
}

// --- Int -----------------------------------------------------------------

func (x *numExport) intBinary(a, b Value) {
	args := []string{FormatIntValue(a), FormatIntValue(b)}
	divByZero := func() error { return DivByZeroError(numExportLine) }
	for _, op := range []struct {
		name string
		f    func(a, b Value) Value
	}{
		{"int_add", IntAdd}, {"int_sub", IntSub}, {"int_mul", IntMul},
		{"int_and", IntAnd}, {"int_or", IntOr}, {"int_xor", IntXor},
	} {
		x.add(op.name, func() string { return intResult(op.f(a, b)) }, args...)
	}
	x.add("int_quo", func() string { v, ok := IntQuo(a, b); return orFault(v, ok, divByZero) }, args...)
	x.add("int_rem", func() string { v, ok := IntRem(a, b); return orFault(v, ok, divByZero) }, args...)
	x.add("int_compare", func() string { return strconv.Itoa(IntCompare(a, b)) }, args...)
	x.add("int_equal", func() string { return strconv.FormatBool(IntEqual(a, b)) }, args...)
	x.add("int_gcd", func() string { return intResult(IntGcd(IntOf(a), IntOf(b)).Value()) }, args...)
	x.add("int_lcm", func() string { return intResult(IntLcm(IntOf(a), IntOf(b)).Value()) }, args...)
	x.add("int_ratio", func() string { return floatBits(IntRatioToFloat(IntOf(a), IntOf(b))) }, args...)
}

func (x *numExport) intUnary(v Value) {
	n, arg := IntOf(v), FormatIntValue(v)
	x.add("int_neg", func() string { return intResult(IntNeg(v)) }, arg)
	x.add("int_not", func() string { return intResult(IntNot(v)) }, arg)
	x.add("int_abs", func() string { return intResult(IntFromBig(new(big.Int).Abs(IntBig(v)))) }, arg)
	x.add("int_sign", func() string { return strconv.Itoa(IntSign(v)) }, arg)
	x.add("int_saturated", func() string { return smallResult(IntSaturated(v)) }, arg)
	x.add("int_wrap64", func() string { return smallResult(Wrap64(v)) }, arg)
	x.add("int_text", func() string { return FormatIntValue(v) }, arg)
	x.add("int_to_float", func() string { return floatBits(IntToFloat(n)) }, arg)
	x.add("int_sqrt", func() string { return intResult(IntSqrt(n).Value()) }, arg)
	x.add("int_bit_count", func() string { return smallResult(IntBitCount(n)) }, arg)
	x.add("int_bit_length", func() string { return smallResult(IntBitLength(n)) }, arg)
	x.add("int_to_decimal", func() string { return decimalText(IntToDecimal(n)) }, arg)
}

func (x *numExport) shift(a, n Value) {
	args := []string{FormatIntValue(a), FormatIntValue(n)}
	x.add("int_shl", func() string {
		v, ok := IntShl(a, n)
		return orFault(v, ok, func() error { return ShiftCountError(numExportLine, n, true) })
	}, args...)
	x.add("int_shr", func() string {
		v, ok := IntShr(a, n)
		return orFault(v, ok, func() error { return ShiftCountError(numExportLine, n, false) })
	}, args...)
}

func (x *numExport) digits(n, base Value) {
	x.add("int_to_digits", func() string {
		var out []string
		for cur := IntToDigits(IntOf(n), IntOf(base)); cur != nil; cur = cur.Tail {
			out = append(out, intResult(cur.Head.Value()))
		}
		return strings.Join(out, " ")
	}, FormatIntValue(n), FormatIntValue(base))
}

func (x *numExport) fromDigits(base Value, digits []Value) {
	args := []string{FormatIntValue(base)}
	var list *List[Int]
	for _, d := range slices.Backward(digits) {
		list = Cons(IntOf(d), list)
	}
	for _, d := range digits {
		args = append(args, FormatIntValue(d))
	}
	x.add("int_from_digits", func() string { return intOptionText(IntFromDigits(list, IntOf(base))) }, args...)
}

func (x *numExport) intCases() {
	edges := intEdges()
	for _, e := range edges {
		x.intUnary(IntFromBig(e))
	}
	for range 300 {
		x.intUnary(IntFromBig(x.randomBig(1100)))
	}
	// Ints whose Float is a tie, and ones at the end of Float's range.
	for _, bit := range []uint{54, 55, 64, 90, 1023, 1024} {
		for _, d := range []int64{-3, -1, 1, 2, 3} {
			v := new(big.Int).Lsh(big.NewInt(1<<53+d), bit-53)
			for _, off := range []int64{-1, 0, 1} {
				half := new(big.Int).Lsh(bigOne, bit-54)
				w := new(big.Int).Add(v, half)
				w.Add(w, big.NewInt(off))
				x.add("int_to_float", func() string { return floatBits(IntToFloat(BigIntOf(w))) }, w.String())
			}
		}
	}
	for range 700 {
		x.intBinary(x.int(edges), x.int(edges))
	}
	for _, v := range []Value{int64(0), int64(5), int64(math.MinInt64), IntFromBig(pow10(30))} {
		x.intBinary(v, int64(0))
		x.intBinary(v, int64(-1))
	}
	// Fractions whose Float is subnormal, zero, infinite or a tie.
	for range 400 {
		num, den := x.randomBig(200), new(big.Int).Abs(x.randomBig(200))
		den.Add(den, bigOne)
		switch x.rng.Intn(4) {
		case 0:
			den.Lsh(den, uint(900+x.rng.Intn(300)))
		case 1:
			num.Lsh(num, uint(800+x.rng.Intn(300)))
		case 2:
			num.SetInt64(x.rng.Int63n(1<<12) - 1<<11)
			den = new(big.Int).Lsh(bigOne, uint(1060+x.rng.Intn(20)))
		}
		x.add("int_ratio", func() string { return floatBits(IntRatioToFloat(BigIntOf(num), BigIntOf(den))) }, num.String(), den.String())
	}
	counts := []Value{int64(0), int64(1), int64(-1), int64(31), int64(62), int64(63), int64(-63), int64(64), int64(65), int64(-65), int64(200), int64(-200)}
	for range 500 {
		x.shift(x.int(edges), counts[x.rng.Intn(len(counts))])
	}
	huge := IntFromBig(pow10(25))
	for _, a := range []Value{int64(0), int64(-1), int64(7), huge, IntNeg(huge)} {
		x.shift(a, int64(-(maxShift + 1)))
		x.shift(a, int64(maxShift+1))
		x.shift(a, huge)
		x.shift(a, IntNeg(huge))
	}
	for _, base := range []Value{int64(0), int64(1), int64(-1), int64(2), int64(-2), int64(3), int64(10), int64(-10), int64(math.MaxInt64), int64(math.MinInt64), huge} {
		for _, exp := range []Value{int64(-1), int64(0), int64(1), int64(2), int64(3), int64(18), int64(19), int64(39), int64(40), int64(62), int64(63), int64(64), int64(100), int64(math.MaxInt64), huge, IntAdd(huge, int64(1)), IntNeg(huge)} {
			x.add("int_pow", func() string { return intResult(IntPow(IntOf(base), IntOf(exp)).Value()) }, FormatIntValue(base), FormatIntValue(exp))
		}
	}
	bases := []Value{int64(1), int64(0), int64(-3), int64(2), int64(7), int64(10), int64(16), int64(math.MaxInt64), huge}
	for range 250 {
		base, n := bases[x.rng.Intn(len(bases))], x.int(edges)
		x.digits(n, base)
		x.digits(IntFromBig(new(big.Int).Abs(IntBig(n))), base)
		digits := make([]Value, x.rng.Intn(30))
		for i := range digits {
			digits[i] = int64(x.rng.Intn(7))
			if x.rng.Intn(60) == 0 {
				digits[i] = x.int(edges)
			}
		}
		x.fromDigits(base, digits)
	}
	texts := []string{
		"", "+", "-", "+5", "-0", "+0", "007", "-007", "1.5", "0x10", "0b11", "1_000", "99999999999999999999_0", " 1", "--1", "+-1",
		"9223372036854775807", "9223372036854775808", "-9223372036854775808", "-9223372036854775809", "+9223372036854775808",
		"99999999999999999999abc", "abc", "1 2", "\t9\n", "  3  ", "\u00a03\u3000", "\u20093\u2028", "\u200b3", "\u0663", "\v\f3\r", "\u00853", "0000000000000000000000001",
	}
	for range 200 {
		texts = append(texts, FormatIntValue(x.int(edges)))
	}
	for _, s := range texts {
		x.add("int_parse", func() string {
			v, ok := ParseIntValue(s)
			if !ok {
				return "none"
			}
			return intResult(v)
		}, s)
		x.add("string_to_int", func() string { return intOptionText(StringToInt(s)) }, s)
	}
}

func (x *numExport) fixedWidthCases() {
	edges := intEdges()
	for range 250 {
		a, b := x.int(edges), x.int(edges)
		for _, op := range []struct {
			name string
			f    func(a, b Int) int64
		}{
			{"int_wrapping_add", IntWrapAdd}, {"int_wrapping_sub", IntWrapSub}, {"int_wrapping_mul", IntWrapMul},
			{"int_wrapping_add_32", IntWrapAdd32}, {"int_wrapping_sub_32", IntWrapSub32}, {"int_wrapping_mul_32", IntWrapMul32},
			{"int_rotate_left_32", IntRotateLeft32}, {"int_rotate_left_64", IntRotateLeft64},
		} {
			x.add(op.name, func() string { return smallResult(op.f(IntOf(a), IntOf(b))) }, FormatIntValue(a), FormatIntValue(b))
		}
		for _, op := range []struct {
			name string
			f    func(n Int) int64
		}{
			{"int_leading_zeros_32", IntLeadingZeros32}, {"int_leading_zeros_64", IntLeadingZeros64},
			{"int_trailing_zeros_32", IntTrailingZeros32}, {"int_trailing_zeros_64", IntTrailingZeros64},
			{"int_swap_bytes_16", IntSwapBytes16}, {"int_swap_bytes_32", IntSwapBytes32}, {"int_swap_bytes_64", IntSwapBytes64},
		} {
			x.add(op.name, func() string { return smallResult(op.f(IntOf(a))) }, FormatIntValue(a))
		}
		width := b
		if x.rng.Intn(4) > 0 {
			width = []Value{int64(1), int64(2), int64(8), int64(16), int64(32), int64(63), int64(64), int64(65), int64(100), int64(128), int64(0)}[x.rng.Intn(11)]
		}
		x.add("int_wrap_signed", func() string { return intResult(IntWrapSigned(IntOf(a), IntOf(width)).Value()) }, FormatIntValue(a), FormatIntValue(width))
	}
}

// --- Decimal ---------------------------------------------------------------

func (x *numExport) decimalUnary(d Decimal) {
	arg := decimalText(d)
	x.add("decimal_text", func() string { return DecimalToString(d) }, arg)
	x.add("decimal_inspect", func() string { return DecimalInspect(d) }, arg)
	x.add("decimal_normalize", func() string { return decimalText(DecimalNormalize(d)) }, arg)
	x.add("decimal_negate", func() string { return decimalText(NegDecimal(d)) }, arg)
	x.add("decimal_abs", func() string { return decimalText(d.Abs()) }, arg)
	x.add("decimal_sign", func() string { return strconv.Itoa(d.Sign()) }, arg)
	x.add("decimal_is_zero", func() string { return strconv.FormatBool(d.IsZero()) }, arg)
	x.add("decimal_to_int", func() string { return intResult(DecimalToInt(d).Value()) }, arg)
	x.add("decimal_to_float", func() string { return floatBits(DecimalToFloat(d)) }, arg)
}

func (x *numExport) decimalBinary(a, b Decimal) {
	args := []string{decimalText(a), decimalText(b)}
	x.add("decimal_add", func() string { return decimalText(AddDecimal(a, b)) }, args...)
	x.add("decimal_sub", func() string { return decimalText(SubDecimal(a, b)) }, args...)
	x.add("decimal_mul", func() string { return decimalText(MulDecimal(a, b)) }, args...)
	x.add("decimal_quo", func() string { return decimalText(DivDecimal(a, b, numExportLine)) }, args...)
	x.add("decimal_rem", func() string { return decimalText(ModDecimal(a, b, numExportLine)) }, args...)
	x.add("decimal_compare", func() string { return strconv.Itoa(int(DecimalCompare(a, b).Tag)) }, args...)
	x.add("decimal_equal", func() string { return strconv.FormatBool(EqDecimal(a, b)) }, args...)
	x.add("decimal_divide_exact", func() string { return optionText(DecimalDivideExact(a, b), decimalText) }, args...)
}

func (x *numExport) decimalRounding(a, b Decimal, scale Int, mode RoundingMode) {
	x.add("decimal_round", func() string { return decimalText(DecimalRound(a, scale, mode)) }, decimalText(a), scale.String(), mode.String())
	x.add("decimal_divide", func() string { return decimalText(DecimalDivide(a, b, scale, mode)) }, decimalText(a), decimalText(b), scale.String(), mode.String())
	x.add("decimal_sqrt", func() string { return decimalText(DecimalSqrt(a, scale, mode)) }, decimalText(a), scale.String(), mode.String())
}

func (x *numExport) decimalExact(d Decimal, scale Int) {
	x.add("decimal_round_exact", func() string { return optionText(DecimalRoundExact(d, scale), decimalText) }, decimalText(d), scale.String())
	x.add("decimal_sqrt_exact", func() string { return optionText(DecimalSqrtExact(d, scale), decimalText) }, decimalText(d), scale.String())
}

func (x *numExport) decimalPow(d Decimal, exp Int) {
	x.add("decimal_pow", func() string { return decimalText(DecimalPow(d, exp)) }, decimalText(d), exp.String())
}

func (x *numExport) floatToDecimal(f float64, scale Int, mode RoundingMode) {
	x.add("float_to_decimal", func() string { return optionText(FloatToDecimal(f, scale, mode), decimalText) }, floatBits(f), scale.String(), mode.String())
}

var numExportModes = []RoundingMode{RoundUp, RoundDown, RoundCeiling, RoundFloor, RoundHalfUp, RoundHalfDown, RoundHalfEven}

func (x *numExport) decimalCases() {
	for range 500 {
		a, b := x.decimal(), x.decimal()
		x.decimalUnary(a)
		x.decimalBinary(a, b)
		// The same value at another scale, for the comparisons.
		x.decimalBinary(a, a.rescaleUp(a.Scale+int32(x.rng.Intn(4))))
		x.decimalRounding(a, b, SmallInt(int64(x.rng.Intn(30)-6)), numExportModes[x.rng.Intn(7)])
		x.decimalExact(a, SmallInt(int64(x.rng.Intn(30)-6)))
		x.decimalPow(a, SmallInt(int64(x.rng.Intn(14)-1)))
		square := MulDecimal(a, a)
		x.decimalExact(square, SmallInt(int64(max(a.Scale, 0))+int64(x.rng.Intn(3))-1))
	}
	// Decimals of Float's extremes and past them.
	for _, m := range []int64{0, 1, -1, 17976931348623157, 17976931348623159, 49406564584124654, -24703282292062327, -24703282292062328} {
		for _, scale := range []int32{-400, -330, -311, -309, -308, -293, -292, -291, 0, 300, 322, 323, 324, 325, 339, 340, 341, 345, 400, math.MaxInt32} {
			d := Decimal{Mantissa: big.NewInt(m), Scale: scale}
			if scale == math.MaxInt32 && m != 0 {
				continue // two billion digits of text in Go
			}
			if scale != math.MaxInt32 {
				x.add("decimal_to_float", func() string { return floatBits(DecimalToFloat(d)) }, decimalText(d))
			}
			x.add("decimal_normalize", func() string { return decimalText(DecimalNormalize(d)) }, decimalText(d))
		}
	}
	// Every mode on every tie, just beside it, and exactly on a digit, for
	// both signs, odd and even kept digits and a kept digit of 0.
	three := Decimal{Mantissa: big.NewInt(3), Scale: 0}
	for _, mode := range numExportModes {
		for _, kept := range []int64{0, 1, 2, 9, 10, 12, 13, 99} {
			for _, rest := range []int64{0, 1, 4999, 5000, 5001, 9999} {
				for _, sign := range []int64{1, -1} {
					d := Decimal{Mantissa: big.NewInt(sign * (kept*10000 + rest)), Scale: 6}
					x.add("decimal_round", func() string { return decimalText(DecimalRound(d, SmallInt(2), mode)) }, decimalText(d), "2", mode.String())
					e := Decimal{Mantissa: d.Mantissa, Scale: 2}
					x.add("decimal_round", func() string { return decimalText(DecimalRound(e, SmallInt(-2), mode)) }, decimalText(e), "-2", mode.String())
					n := MulDecimal(d, three)
					x.add("decimal_divide", func() string { return decimalText(DecimalDivide(n, three, SmallInt(2), mode)) }, decimalText(n), decimalText(three), "2", mode.String())
				}
			}
		}
		for _, f := range []float64{0.5, 1.5, 2.5, -0.5, -2.5, 0.125, 0.375, -0.125, 2.675, 1.005, 0.1, 1e300, 5e-324, 0, math.Copysign(0, -1), 1250, 1350} {
			for _, scale := range []int64{-3, -2, 0, 1, 2, 20} {
				x.floatToDecimal(f, SmallInt(scale), mode)
			}
		}
	}
	edges := floatEdges()
	for range 600 {
		x.floatToDecimal(x.float(edges), SmallInt(int64(x.rng.Intn(60)-20)), numExportModes[x.rng.Intn(7)])
	}
	x.decimalParseCases()
}

func (x *numExport) decimalParseCases() {
	texts := []string{
		"", " ", "5", "+5", "-5", "0", "-0", "0.00", "-0.0", "1.50", "1.", ".5", ".", "+", "-", "--5", "+-5", "1.2.3", "1e3", "5d", "5D", "5dD", "5Dd", "5dd", "d", "1 0", "1,0", "0x1",
		"_5", "5_", "1__0", "1_000.00", "1_000.0_1", "1_.5", "1._5", "1.5_", "007.70", "\u0663", "123456789012345678901234567890.5", " 1", "-1_0.25d", "-1.5D",
	}
	for range 200 {
		texts = append(texts, x.decimal().Display())
	}
	for _, s := range texts {
		x.add("string_to_decimal", func() string { return optionText(StringToDecimal(s), decimalText) }, s)
		x.add("decimal_parse_lexeme", func() string {
			d, err := ParseDecimalLexeme(s)
			if err != nil {
				return "none"
			}
			return decimalText(d)
		}, s)
	}
}

// decimalFaultCases are the scales and powers no Decimal holds. Each faults
// before it computes the power of ten it names.
func (x *numExport) decimalFaultCases() {
	at := func(m int64, scale int32) Decimal { return Decimal{Mantissa: big.NewInt(m), Scale: scale} }
	low, high := at(1, math.MinInt32), at(1, math.MaxInt32)
	x.decimalBinary(low, high)
	x.decimalBinary(high, low)
	x.decimalBinary(at(0, math.MaxInt32), at(3, -5))
	x.add("decimal_divide_exact", func() string { return optionText(DecimalDivideExact(at(0, math.MaxInt32), at(1, 5)), decimalText) }, "0@2147483647", "1@5")
	for _, d := range []Decimal{low, at(5, 0)} {
		x.decimalBinary(d, at(0, d.Scale))
	}
	x.add("decimal_to_int", func() string { return intResult(DecimalToInt(low).Value()) }, decimalText(low))
	one, half := at(1, 0), at(5, 1)
	past := []Int{SmallInt(1<<32 + 2), SmallInt(-1<<32 - 2), SmallInt(math.MaxInt32 + 1), SmallInt(math.MinInt32 - 1), SmallInt(math.MaxInt64), BigIntOf(pow10(30)), BigIntOf(new(big.Int).Neg(pow10(30)))}
	for _, scale := range past {
		for _, d := range []Decimal{half, at(0, 0), at(-4, 0)} {
			x.decimalRounding(d, one, scale, RoundHalfEven)
			x.decimalRounding(d, at(0, 0), scale, RoundHalfEven)
			x.decimalExact(d, scale)
		}
		x.floatToDecimal(1.5, scale, RoundHalfEven)
		x.floatToDecimal(math.NaN(), scale, RoundHalfEven)
		x.floatToDecimal(math.Inf(1), scale, RoundHalfEven)
	}
	minScale, maxScale := SmallInt(math.MinInt32), SmallInt(math.MaxInt32)
	x.decimalRounding(low, one, maxScale, RoundUp)
	x.decimalRounding(high, one, minScale, RoundUp)
	x.decimalExact(low, maxScale)
	x.decimalExact(high, minScale)
	x.decimalRounding(low, at(1, 1), SmallInt(0), RoundUp)
	for _, f := range []float64{1, 1.5, 0, 0.1, 5e-324, math.MaxFloat64} {
		x.floatToDecimal(f, minScale, RoundHalfEven)
	}
	huge := BigIntOf(pow10(25))
	odd := BigIntOf(new(big.Int).Add(pow10(25), bigOne))
	for _, d := range []Decimal{at(0, 0), at(1, 0), at(-1, 0), at(2, 0), at(0, 2), at(1, 1), at(-15, 1), at(1, -1), at(1, 1<<30), at(1, -1<<30)} {
		for _, exp := range []Int{SmallInt(-1), SmallInt(0), SmallInt(1), SmallInt(3), SmallInt(math.MaxInt32 + 1), SmallInt(math.MaxInt32 + 2), SmallInt(math.MaxInt64), huge, odd, BigIntOf(new(big.Int).Neg(pow10(25)))} {
			if exp.Sign() > 0 && d.Scale == 1<<30 {
				if _, small := exp.Int64(); !small || exp.Saturated() > 3 {
					continue // its text has a billion digits
				}
				if exp.Saturated() == 3 {
					continue
				}
			}
			if exp.Saturated() >= 3 && d.Scale == -1<<30 {
				continue
			}
			x.decimalPow(d, exp)
		}
	}
}

// --- Float -----------------------------------------------------------------

func (x *numExport) floatText(f float64) {
	x.add("float_text", func() string { return FormatFloat(f) }, floatBits(f))
}

func (x *numExport) floatRound(f float64, scale Int, mode RoundingMode) {
	x.add("float_round", func() string { return floatBits(FloatRound(f, scale, mode)) }, floatBits(f), scale.String(), mode.String())
}

func (x *numExport) floatCases() {
	edges := floatEdges()
	unary := func(f float64) {
		arg := floatBits(f)
		x.floatText(f)
		x.add("float_to_int", func() string { return intOptionText(FloatToInt(f)) }, arg)
		x.add("float_hash", func() string { return fmt.Sprintf("%016x", HashFloat(f)) }, arg)
		x.add("float_to_bits_32", func() string { return smallResult(FloatToBits32(f)) }, arg)
		x.add("float_negate", func() string { return floatBits(NegFloat(f)) }, arg)
	}
	for _, f := range edges {
		unary(f)
	}
	for range 800 {
		unary(x.float(edges))
	}
	for range 4000 {
		x.floatText(math.Float64frombits(x.rng.Uint64()))
	}
	// Floats whose exact digits end in 5 one past the shortest text, where
	// two texts are equally near.
	for range 3000 {
		x.floatText(math.Ldexp(float64(1<<52+x.rng.Int63n(1<<52)), -1-x.rng.Intn(6)))
		x.floatText(math.Ldexp(float64(1+x.rng.Int63n(1<<uint(1+x.rng.Intn(52)))), 30-x.rng.Intn(90)))
	}
	// Every power of two and of ten and the Floats beside each: the
	// interval a shortest text must stay in is lopsided at a power of two.
	powers := []float64{}
	for e := -1074; e <= 1023; e++ {
		powers = append(powers, math.Ldexp(1, e))
	}
	for e := -323; e <= 308; e++ {
		f, _ := strconv.ParseFloat(fmt.Sprintf("1e%d", e), 64)
		powers = append(powers, f)
	}
	for _, f := range powers {
		x.floatText(f)
		x.floatText(math.Nextafter(f, 0))
		x.floatText(-math.Nextafter(f, math.Inf(1)))
	}
	for range 700 {
		a, b := x.float(edges), x.float(edges)
		x.add("float_remainder", func() string { return floatBits(ModFloat(a, b)) }, floatBits(a), floatBits(b))
		x.add("float_equal", func() string { return strconv.FormatBool(EqFloat(a, b)) }, floatBits(a), floatBits(b))
		x.floatRound(a, SmallInt(int64(x.rng.Intn(40)-12)), numExportModes[x.rng.Intn(7)])
		n := IntOf(x.int(intEdges()))
		x.add("float_from_bits", func() string { return floatBits(FloatFromBits(n)) }, n.String())
		x.add("float_from_bits_32", func() string { return floatBits(FloatFromBits32(n)) }, n.String())
	}
	for _, f := range edges {
		x.add("float_equal", func() string { return strconv.FormatBool(EqFloat(f, f)) }, floatBits(f), floatBits(f))
		for _, mode := range numExportModes {
			for _, scale := range []Int{SmallInt(-5000), SmallInt(-309), SmallInt(-308), SmallInt(-2), SmallInt(0), SmallInt(1), SmallInt(2), SmallInt(17), SmallInt(330), SmallInt(1099), SmallInt(1100), BigIntOf(pow10(20)), BigIntOf(new(big.Int).Neg(pow10(20)))} {
				x.floatRound(f, scale, mode)
			}
		}
	}
	x.floatParseCases(edges)
}

func (x *numExport) floatParseCases(edges []float64) {
	texts := []string{
		"", " ", "19.99", "+2.5", "-0", "-0.0", "+0", "1e3", "1E3", "2.5E-2", "1e+3", "  3.5\n", "\u00a01\u3000", "007.50", "1e-400", "-1e-400", "1e400", "-1e400", "1e309", "1.7976931348623157e308",
		"1.7976931348623158e308", "1.7976931348623159e308", "179769313486231580793728971405301e276", "2.4703282292062327e-324", "2.4703282292062328e-324", "4.9e-324", "2.2250738585072011e-308",
		".5", "5.", "1.2.3", "1e", "1e+", "1e+-3", "e5", "1e5e5", "1e5.5", "0x1p4", "1_000.5", "Inf", "+Inf", "inf", "infinity", "NaN", "nan", "1,5", "1 .5", "-", "+", ".", "+.5", "\u0663", "\u221e",
		"9007199254740993", "9007199254740992.99999999999999999999", "9007199254740993.00000000000000000000000000000001", "0e999999999999999999999", "0.0e-99999999999999", "1e99999999999999999999", "1e-99999999999999999999",
		"0." + strings.Repeat("0", 400) + "1e401", "1" + strings.Repeat("0", 400) + "e-400",
		// Go reads no exponent digit past 10000, so these are not 1.
		"1" + strings.Repeat("0", 20000) + "e-20000", "1" + strings.Repeat("0", 100000) + "e-100000", "0." + strings.Repeat("0", 99999) + "1e100000", "0." + strings.Repeat("0", 99999) + "1e+00100000",
	}
	for range 900 {
		f := math.Abs(x.float(edges))
		if math.IsNaN(f) || math.IsInf(f, 0) {
			continue
		}
		texts = append(texts, FormatFloat(f), strconv.FormatFloat(-f, 'e', x.rng.Intn(24), 64))
		// The exact midpoint of two neighboring Floats, and a digit past it.
		if next := math.Nextafter(f, math.Inf(1)); !math.IsInf(next, 0) {
			mid := new(big.Rat).SetFloat64(f)
			mid.Add(mid, new(big.Rat).SetFloat64(next))
			mid.Quo(mid, big.NewRat(2, 1))
			text := RatToDecimal(mid).Display()
			texts = append(texts, text, text+"1")
		}
	}
	for _, s := range texts {
		x.add("string_to_float", func() string { return optionText(StringToFloat(s), floatBits) }, s)
	}
}
