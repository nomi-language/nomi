package stdlocale_test

import (
	"errors"
	"fmt"
	"math"
	"math/big"
	"strings"

	"github.com/nomi-language/nomi/internal/cldrdata"
	"github.com/nomi-language/nomi/internal/cldrfull"
	"github.com/nomi-language/nomi/internal/stdformat"
	"github.com/nomi-language/nomi/internal/stdplural"
	"github.com/nomi-language/nomi/rt"
)

// The part of TestLocaleExport for the functions that write and read numbers,
// money, lists, dates and lengths of time, pick plural categories and compare
// text. Every locale of the full data has each function's short cases, and
// broadLocales, in several programs, have the long ones.

// broadLocales are locales whose rules differ: digits, separators, grouping,
// signs, plural categories, currency patterns, eras and calendars. The last
// are tags no program lists.
var broadLocales = strings.Fields("en en-IN en-AU de de-CH de-AT fr fr-CH fr-CA es es-MX pt pt-PT pl ru lt lv sl cs mt ar ar-EG he fa ur ckb hi bn mr ne my " +
	"sv fi et bg hu nl it cy ga gv dsb ja zh zh-Hant ko th vi id sw af eu ka " +
	"und en-u-nu-deva ar-EG-u-nu-latn hi-u-nu-native th-u-nu-thai fa-u-nu-latn de-u-nu-xxxx zh-u-nu-hanidec sr-Latn-ME ff-Adlm gsw-LI xx tlh")

// formatPrograms writes the data of the programs the format cases run in.
func (x *localeExport) formatPrograms() {
	cldrfull.Resolver = stdformat.ResolveSkeleton
	few := []string{"de", "en-GB", "fr-CA", "ar-EG", "hi"}
	x.program("full", cldrfull.Bundle(nil, cldrdata.AllParts, nil))
	x.program("source", cldrfull.Select(cldrdata.Selection{Locales: few, Parts: cldrdata.AllParts, Source: "de"}))
	x.program("skeletons", cldrfull.Bundle(few, cldrdata.AllParts&^cldrdata.PartSkeletons, skeletons))
	x.program("east", cldrfull.Bundle([]string{"zh", "zh-Hant", "ja", "ko"}, cldrdata.AllParts, nil))
	x.program("web source", cldrfull.Select(cldrdata.Selection{Locales: few, Embedded: []string{"hi"}, Parts: cldrdata.AllParts, Source: "hi"}))
}

// A site is one locale in one program's data.
type site struct {
	*localeExport
	data, locale string
	fr           *rt.Frame
}

func (x *localeExport) at(data, locale string) site { return site{x, data, locale, x.frame(data)} }

// write writes a case of a function that takes the locale's data.
func (s site) write(name string, want any, args ...any) {
	s.localeExport.write(name, s.data, want, args...)
}

func (x *localeExport) formats() {
	for _, locale := range x.data["full"].Locales() {
		s := x.at("full", locale)
		s.numbers(false)
		s.plurals(false)
		s.monies(false)
		s.lists(false)
		s.lengths(false)
		s.dates(false)
		s.order(false)
	}
	for _, data := range []string{"full", "source", "web source", "skeletons", "formats", "browser", "empty"} {
		for _, locale := range broadLocales {
			if data != "full" && x.rnd.Intn(4) > 0 {
				continue
			}
			s := x.at(data, locale)
			s.numbers(true)
			s.plurals(true)
			s.monies(true)
			s.lists(true)
			s.lengths(true)
			s.dates(true)
			s.order(true)
		}
	}
	x.orders()
}

// answer is what f answers, or the text of the fault it ends in.
func answer(f func() string) (out any) {
	defer func() {
		if r := recover(); r != nil {
			var fault *rt.Error
			if err, ok := r.(error); !ok || !errors.As(err, &fault) {
				panic(r)
			}
			out = []string{"", fault.Msg}
		}
	}()
	return []string{f()}
}

// numberRead is the answer of a function that reads a number: its value, or
// the error's fields.
func numberRead[T any](r rt.Result[T, rt.NumberParseError]) any {
	if r.Tag == rt.TagOk {
		return []any{encoded(r.Ok)}
	}
	e := r.Err
	return []any{int64(e.Tag), e.At, []byte(e.Text), e.Max, []byte(e.Expected), []byte(e.Found)}
}

func bigInt(text string) rt.Int {
	n, ok := rt.ParseIntValue(text)
	if !ok {
		panic("not an Int: " + text)
	}
	return rt.IntOf(n)
}

// randomInt is an Int of up to 40 digits, most often a short one.
func (x *localeExport) randomInt() rt.Int {
	n := new(big.Int).Rand(x.rnd, new(big.Int).Exp(big.NewInt(10), big.NewInt(int64(1+x.rnd.Intn(1+x.rnd.Intn(40)))), nil))
	if x.rnd.Intn(2) == 0 {
		n.Neg(n)
	}
	return bigInt(n.String())
}

// randomFloat is a Float of any size, one with few digits, or one whose
// digits end in the 5 that rounding turns on.
func (x *localeExport) randomFloat() float64 {
	switch x.rnd.Intn(4) {
	case 0:
		if f := math.Float64frombits(x.rnd.Uint64()); math.Abs(f) < 1e30 {
			return f
		}
		return x.rnd.NormFloat64() * 1e22
	case 1:
		return x.rnd.NormFloat64() * math.Pow10(x.rnd.Intn(12)-4)
	}
	return float64(x.rnd.Intn(4_000_000)-2_000_000) / pick(x, []float64{1, 8, 10, 16, 100, 1000, 200, 2000})
}

// randomDecimal is a Decimal's text.
func (x *localeExport) randomDecimal() string {
	text := x.randomInt().String()
	if scale := x.rnd.Intn(8); scale > 0 {
		text += "." + fmt.Sprintf("%0*d", scale, x.rnd.Intn(int(math.Pow10(scale))))
	}
	return text
}

// garbled is text with a character or two changed for one a number has.
func (x *localeExport) garbled(text string) string {
	rs := []rune(text)
	for range 1 + x.rnd.Intn(2) {
		c := pick(x, []rune(" -+()%.,'’\u00a0\u202f٫٬\u200e\u200f\u061c−0123٣४€$x∞\t\u0301"))
		at := x.rnd.Intn(len(rs) + 1)
		switch {
		case at == len(rs) || x.rnd.Intn(2) == 0:
			rs = append(rs[:at], append([]rune{c}, rs[at:]...)...)
		case x.rnd.Intn(2) == 0:
			rs[at] = c
		default:
			rs = append(rs[:at], rs[at+1:]...)
		}
	}
	return string(rs)
}

// numberTexts are texts read in each broad locale beside the ones the
// functions write.
var numberTexts = []string{
	"", " ", "\u200e", "-", "+", ".", ",", "%", "()", "(", "(1)", "( 1 )", "((1))", "1", "-1", "+1", "1-", "--1", "- 1", "−1", "\u200e-1", "\u200f1", "1 2", "1x", "x1", "0", "00", "-0", "007",
	"1234", "1,234", "1.234", "1 234", "1’234", "12,34", "1,23,456", "1,234,567", "1.234.567", "1,,234", ",123", "123,", "1,234.5", "1.234,5", "1.5", "1,5", ".5", ",5", "5.", "5,", "1.2.3", "1,2,3", "1.5,000",
	"NaN", "-NaN", "∞", "-∞", "∞1", "1∞", "Infinity", "1e5", "12%", "%12", "12 %", "% 12", "-12%", "-%12", "12-%", "%", "(12%)", "12%%", "0.5%", "12.5%", "100\u00a0%", "٪12", "12٪",
	"١٢٣", "१२३", "1२3", "٣٫٥", "١٬٢٣٤", "一二三", "é", "1\u0301", "e\u0301", "👩‍💻", "1👩‍💻", "a\r\nb", "1\r\n",
	strings.Repeat("9", 60), "0." + strings.Repeat("0", 330) + "1", strings.Repeat("9", 310), "1" + strings.Repeat("0", 308),
}

func (s site) numbers(broad bool) {
	small := rt.SmallInt
	ints := []rt.Int{small(0), small(-1234), small(1234567)}
	floats := []float64{1234.5, -0.125}
	percents := []float64{0.125, -12}
	decimals := []string{"-12345.60"}
	if broad {
		ints = append(ints, small(1), small(-7), small(12), small(123), small(9999), small(12345), small(-99999), small(100000), small(math.MinInt64), bigInt("123456789012345678901234567890"))
		floats = append(floats, 0, math.Copysign(0, -1), 0.5, 1.5, 2.5, -2.5, 0.05, 0.25, 0.35, 999.9995, 9.5, 99.95, 1e-7, 123456789.987654321, 1e21, 5e-324, math.MaxFloat64, math.NaN(), math.Inf(1), math.Inf(-1), -0.0004, 1191657247416228.25)
		percents = append(percents, 0, 0.005, 0.015, 0.0005, 1, 12.34567, 1e20, math.NaN(), math.Inf(-1), -1e-9)
		decimals = append(decimals, "0", "0.00", "-0.5", "1234.5", "1234567.891", "0.000000000000000000001", "99999999999999999999999.99")
		for range 6 {
			ints = append(ints, s.randomInt())
			floats = append(floats, s.randomFloat(), s.randomFloat())
			percents = append(percents, s.randomFloat())
			decimals = append(decimals, s.randomDecimal())
		}
	}
	// The texts written are read back, whole and garbled.
	written := map[string]bool{}
	keep := func(out any) any {
		if texts := out.([]string); len(texts) == 1 && (broad || len(written) < 3 || strings.Contains(texts[0], "%")) {
			written[texts[0]] = true
			s.numberReads(texts[0])
			if broad {
				s.numberReads(s.garbled(texts[0]))
			}
		}
		return out
	}
	for i, n := range ints {
		grouping := !broad || i%4 > 0
		least := small(0)
		if broad {
			least = pick(s.localeExport, []rt.Int{small(0), small(1), small(3), small(6), small(12), small(-4)})
		}
		want := answer(func() string { return stdformat.HostFormatInt(s.fr, s.locale, n, grouping, least) })
		s.write("int.int_format", keep(want), s.locale, n, grouping, least)
	}
	bounds := [][2]rt.Int{{small(0), small(2)}, {small(0), small(0)}, {small(2), small(2)}, {small(0), small(3)}, {small(1), small(1)}, {small(3), small(8)}, {small(0), small(20)}, {small(5), small(5)}, {small(0), small(1)}}
	for i, f := range floats {
		for j, b := range bounds {
			if !broad && j > 0 || broad && j > 1 && s.rnd.Intn(3) > 0 {
				continue
			}
			grouping := !broad || (i+j)%4 > 0
			want := answer(func() string { return stdformat.HostFormatFloat(s.fr, s.locale, f, b[0], b[1], grouping) })
			s.write("float.float_format", keep(want), s.locale, f, b[0], b[1], grouping)
		}
	}
	for i, f := range percents {
		most := bounds[i%len(bounds)][1]
		want := answer(func() string { return stdformat.HostFormatFloatPercent(s.fr, s.locale, f, most) })
		s.write("float.float_format_percent", keep(want), s.locale, f, most)
	}
	for i, d := range decimals {
		b, grouping := bounds[i%len(bounds)], i%4 < 3
		want := answer(func() string { return stdformat.HostFormatDecimal(s.fr, s.locale, d, b[0], b[1], grouping) })
		s.write("decimal.decimal_format", keep(want), s.locale, d, b[0], b[1], grouping)
		want = answer(func() string { return stdformat.HostFormatDecimalPercent(s.fr, s.locale, d, b[0], b[1]) })
		s.write("decimal.decimal_format_percent", keep(want), s.locale, d, b[0], b[1])
	}
	if !broad {
		return
	}
	for range 12 {
		s.numberReads(pick(s.localeExport, numberTexts))
	}
	if s.data != "full" {
		return
	}
	for _, text := range numberTexts {
		s.numberReads(text)
	}
	if s.locale != "en" {
		return
	}
	// The digits a function refuses.
	huge := bigInt("1" + strings.Repeat("0", 30))
	negative := bigInt("-1" + strings.Repeat("0", 30))
	for _, least := range []rt.Int{huge, negative} {
		want := answer(func() string { return stdformat.HostFormatInt(s.fr, s.locale, small(1), true, least) })
		s.write("int.int_format", want, s.locale, small(1), true, least)
	}
	for _, b := range [][2]rt.Int{{small(2), small(1)}, {small(-1), small(2)}, {negative, huge}, {huge, small(2)}, {small(0), small(-1)}} {
		s.write("float.float_format", answer(func() string { return stdformat.HostFormatFloat(s.fr, s.locale, 1, b[0], b[1], true) }), s.locale, 1.0, b[0], b[1], true)
		s.write("decimal.decimal_format", answer(func() string { return stdformat.HostFormatDecimal(s.fr, s.locale, "1", b[0], b[1], true) }), s.locale, "1", b[0], b[1], true)
		s.write("decimal.decimal_format_percent", answer(func() string { return stdformat.HostFormatDecimalPercent(s.fr, s.locale, "1", b[0], b[1]) }), s.locale, "1", b[0], b[1])
	}
	s.write("float.float_format_percent", answer(func() string { return stdformat.HostFormatFloatPercent(s.fr, s.locale, 1, small(-1)) }), s.locale, 1.0, small(-1))
}

// numberReads reads a text by one or two of the functions that read numbers.
func (s site) numberReads(text string) {
	lenient := s.rnd.Intn(2) == 0
	reads := []func(){
		func() {
			s.write("int.int_parse_in", numberRead(stdformat.HostParseInt(s.fr, text, s.locale, lenient)), text, s.locale, lenient)
		},
		func() {
			s.write("float.float_parse_in", numberRead(stdformat.HostParseFloat(s.fr, text, s.locale, lenient)), text, s.locale, lenient)
		},
		func() {
			s.write("decimal.decimal_parse_in", numberRead(stdformat.HostParseDecimal(s.fr, text, s.locale, lenient)), text, s.locale, lenient)
		},
		func() {
			s.write("float.float_parse_percent_in", numberRead(stdformat.HostParseFloatPercent(s.fr, text, s.locale, lenient)), text, s.locale, lenient)
		},
		func() {
			s.write("decimal.decimal_parse_percent_in", numberRead(stdformat.HostParseDecimalPercent(s.fr, text, s.locale, lenient)), text, s.locale, lenient)
		},
	}
	if strings.ContainsAny(text, "%٪") {
		pick(s.localeExport, reads[3:])()
	}
	pick(s.localeExport, reads[:3])()
}

func (s site) plurals(broad bool) {
	s.write("plural.plural_cardinal_tags", stdplural.HostCardinalTags(s.fr, s.locale), s.locale)
	s.write("plural.plural_ordinal_tags", stdplural.HostOrdinalTags(s.fr, s.locale), s.locale)
	cardinals := strings.Fields("0 1 2 3 5 11 21 1.0 0.5 1000000")
	ordinals := strings.Fields("1 2 3 4 11 21")
	if broad {
		cardinals = append(cardinals, strings.Fields("-1 4 6 7 8 9 10 12 13 14 19 20 22 25 40 60 80 100 101 102 103 111 121 1000 1000000.0 1.1 1.2 1.5 1.10 2.0 2.4 0.0 0.1 0.21 10.0 10.1 3.4 "+
			"123456789012345678901234567890 123456789012345678901234567891 100000000000000000000000000 0.00000000000000000000001 x")...)
		for range 10 {
			cardinals = append(cardinals, s.randomDecimal())
		}
		ordinals = append(ordinals, strings.Fields("0 5 6 7 8 9 10 12 13 14 22 23 40 80 93 100 101 111 800 1000 -3 123456789012345678901234567893")...)
	}
	for _, text := range cardinals {
		s.write("plural.plural_cardinal_tag", stdplural.HostCardinalTag(s.fr, s.locale, text), s.locale, text)
	}
	for _, text := range ordinals {
		n := bigInt(text)
		s.write("plural.plural_ordinal_tag", stdplural.HostOrdinalTag(s.fr, s.locale, n), s.locale, n)
	}
}

func (s site) monies(broad bool) {
	type currency struct {
		code   string
		digits int64
		iso    bool
	}
	currencies := []currency{{"EUR", 2, true}, {"USD", 2, true}, {"JPY", 0, true}, {"BTC", 8, false}}
	amounts := []string{"1234.5", "-1"}
	if broad {
		currencies = append(currencies, currency{"GBP", 2, true}, currency{"BHD", 3, true}, currency{"INR", 2, true}, currency{"CHF", 2, true}, currency{"PLN", 2, true},
			currency{"PTS", 0, false}, currency{"ZZZ", 2, true}, currency{"EUR", 2, false})
		amounts = append(amounts, "0", "1", "-0.00", "1.00", "2", "5", "-1234567.891", s.randomDecimal(), s.randomDecimal())
	}
	read := func(text string, c currency) {
		lenient, digits := s.rnd.Intn(2) == 0, rt.SmallInt(c.digits)
		want := numberRead(stdformat.HostParseMoney(s.fr, text, s.locale, c.code, digits, c.iso, lenient))
		s.write("money/format.money_parse_raw", want, text, s.locale, c.code, digits, c.iso, lenient)
	}
	for i, c := range currencies {
		for j, amount := range amounts {
			if !broad && (i+j)%2 == 0 || broad && s.rnd.Intn(3) > 0 {
				continue
			}
			display, accounting, digits := int64(s.rnd.Intn(4)), s.rnd.Intn(2) == 0, rt.SmallInt(c.digits)
			text := stdformat.HostFormatMoney(s.fr, s.locale, amount, c.code, digits, c.iso, display, accounting)
			s.write("money/format.money_format_raw", text, s.locale, amount, c.code, digits, c.iso, display, accounting)
			read(text, c)
			if broad {
				read(s.garbled(text), c)
				read(text, pick(s.localeExport, currencies))
			}
		}
	}
	if broad {
		for _, text := range []string{"", "€", "1", "€1", "1€", "1 €", "€ 1", "EUR 1", "1 EUR", "1EUR", "EUR1", "-€1", "€-1", "(€1)", "$1", "1 zł", "1 euros", "\u200e€1", "\u200e€\u200e1", "1.234", "1.23456", "1 € 2", "€1€", "NaN", "∞", "€∞", "e1", " 1 € ", "USD"} {
			read(text, currencies[0])
		}
	}
}

func (s site) lists(broad bool) {
	items := []string{"a", "{0}", "", "{1} é", "z"}
	for style := int64(1); style <= 3; style++ {
		for width := int64(1); width <= 3; width++ {
			for n := range 6 {
				if !broad && n != 2+int(style+width)%3 || n > len(items) {
					continue
				}
				s.write("strings.join_list_raw", stdformat.HostJoinList(s.fr, s.locale, items[:n], style, width), s.locale, items[:n], style, width)
			}
		}
	}
	if broad {
		s.write("strings.join_list_raw", stdformat.HostJoinList(s.fr, s.locale, items[:3], 0, 9), s.locale, items[:3], 0, 9)
	}
}

// lengths writes the cases of times from now and of durations.
func (s site) lengths(broad bool) {
	small := rt.SmallInt
	for unit := int64(0); unit < 8; unit++ {
		counts := []rt.Int{small(int64(s.rnd.Intn(7) - 3))}
		if broad {
			counts = append(counts, small(-2), small(-1), small(0), small(1), small(2), small(5), small(-21), small(12345), s.randomInt())
		}
		for i, n := range counts {
			numeric := s.rnd.Intn(2) == 0
			if broad && i > 0 && i < 6 {
				numeric = i%2 == int(unit)%2
			}
			s.write("calendar.relative_format_raw", stdformat.HostFormatRelative(s.fr, s.locale, n, unit, numeric), s.locale, n, unit, numeric)
		}
	}
	nanos := []string{"5400000000000", "-1001001001"}
	if broad {
		nanos = append(nanos, "0", "1", "-1", "999", "1000", "60000000000", "3600000000000", "86399999999999", "7384005006007", "-7384005006007", "2000002", "123456789012345678901234567890", "11111111111111111111111")
	}
	for i, text := range nanos {
		n, width := bigInt(text), int64(1+i%3)
		if broad {
			width = int64(s.rnd.Intn(5))
		}
		s.write("duration.duration_format_raw", stdformat.HostFormatDuration(s.fr, s.locale, n, width), s.locale, n, width)
	}
}

// A moment is a year and std's fields_of a value.
type moment struct {
	year   rt.Int
	fields []int64
}

// The parts a value has, as the last of its fields says.
const (
	aDate  = 1
	aTime  = 2
	aPlace = 4
)

// randomMoment is a value with the parts has names, half of them where a
// name, a clock or an era changes.
func (x *localeExport) randomMoment(has int64) moment {
	year := pick(x, []string{"2026", "2026", "1999", "2024", "26", "7", "1", "0", "-43", "12345", "-123456789012345678901"})
	m := moment{bigInt(year), []int64{1, 1, 0, 0, 0, 0, 0, has}}
	if has&aDate != 0 {
		m.fields[0], m.fields[1] = 1+x.rnd.Int63n(12), 1+x.rnd.Int63n(28)
	} else {
		m.year = rt.SmallInt(1970)
	}
	if has&aTime != 0 {
		m.fields[2], m.fields[3] = pick(x, []int64{0, 1, 9, 11, 12, 13, 21, 23}), pick(x, []int64{0, 5, 30, 59})
		m.fields[4], m.fields[5] = pick(x, []int64{0, 7, 59}), pick(x, []int64{0, 123456789, 5000000})
	}
	if has&aPlace != 0 {
		m.fields[6] = pick(x, []int64{0, 7200, -12600, 20700, -36000, 3600, 45})
	}
	return m
}

// skeletons are the ones programs write, and forms each field has.
var skeletons = strings.Fields("yMMMd MMMMd MMMMEEEEd yMd yMMdd LLLL LLL GyMMMd y M d E EEEE EEEEE yM yMMM yMMMM MMM MMMd MMMEd yMMMEd yMMMMEEEEd yy Gy GGGGy GGGGGyMd dMMMMMy " +
	"jm hm Hm Hms hms j h H jj jjmm ms m s SSS HmsSSS jmsSSSSSSSSS yMMMdjm yMMMdjmm MMMdjm MMMMEEEEdjm EEEEjm yMMMMdjms Ejm yMdHm yMMMMEEEEdHms GyMMMdjm")

// randomSkeleton names some fields, each at any width, in any order.
func (x *localeExport) randomSkeleton() string {
	forms := []string{"GGGGG", "yyyy", pick(x, []string{"MMMMM", "LLLLL"}), "dd", "EEEEE", pick(x, []string{"jj", "hh", "HH"}), "mm", "ss", "SSSSSSSSS"}
	x.rnd.Shuffle(len(forms), func(i, j int) { forms[i], forms[j] = forms[j], forms[i] })
	var b strings.Builder
	for _, f := range forms[:1+x.rnd.Intn(5)] {
		b.WriteString(f[:1+x.rnd.Intn(len(f))])
	}
	return b.String()
}

var dateTexts = []string{"", " ", "10/20/26", "10/20/2026", "20/10/2026", "20.10.26", "20.10.2026", "2026-10-20", "26-10-20", "2/30/2026", "30.2.2026", "13/13/13", "1/1/1", "1/1/001", "Oct 20, 2026", "oct 20 2026", "Oct. 20, 2026", "October 20, 2026",
	"Tuesday, October 20, 2026", "20 October 2026", "20 oct. 2026", "20. Oktober 2026", "2026年10月20日", "0/1/2026", "1/0/2026", "10/20/2026 x", "10 / 20 / 2026", "١٠/٢٠/٢٠٢٦", "\u200e10/20/2026", "10/20/123456789012345678901234567890", "10//2026", "10/20"}

var timeTexts = []string{"", "9:05 AM", "9:05 am", "9:05 a.m.", "9:05AM", "9:05\u202fPM", "12:00 AM", "12:30 PM", "13:00 PM", "9:05", "21:30", "21.30", "21h30", "24:00", "25:00", "12:60", "12:30:61", "12:30:15", "9:5", "009:05", "21:30 h", "21:30:05 UTC", "下午9:30", "९:०५", "9 05 PM"}

func calendarRead(kind int64, reason, value string) any {
	if kind == 0 {
		return []any{[]byte(value)}
	}
	return []any{kind, []byte(reason)}
}

func (s site) dates(broad bool) {
	x := s.localeExport
	readDate := func(text, spec string) {
		lenient := s.rnd.Intn(2) == 0
		r := stdformat.HostParseDateStyle(s.fr, text, s.locale, spec, lenient)
		want := calendarRead(r.Kind, r.Reason, fmt.Sprintf("%s-%d-%d", r.Value.Year, r.Value.Month, r.Value.Day))
		s.write("calendar.date_parse_style", want, text, s.locale, spec, lenient)
	}
	readTime := func(text, spec string) {
		lenient := s.rnd.Intn(2) == 0
		r := stdformat.HostParseTimeStyle(s.fr, text, s.locale, spec, lenient)
		want := calendarRead(r.Kind, r.Reason, fmt.Sprintf("%d:%d:%d.%d", r.Value.Hour, r.Value.Minute, r.Value.Second, r.Value.Nanosecond))
		s.write("calendar.time_parse_style", want, text, s.locale, spec, lenient)
	}
	// What a reader may write for a text.
	retyped := func(text string) string {
		switch s.rnd.Intn(6) {
		case 0:
			return strings.ToUpper(text)
		case 1:
			return strings.ToLower(text)
		case 2:
			return strings.ReplaceAll(text, ".", "")
		case 3:
			return strings.ReplaceAll(strings.ReplaceAll(text, ",", ""), " ", "  ")
		}
		return s.garbled(text)
	}
	style := func(m moment, spec string) string {
		text := stdformat.HostFormatCivilStyle(s.fr, s.locale, m.year, m.fields, spec)
		s.write("calendar.civil_format_style", text, s.locale, m.year, m.fields, spec)
		return text
	}
	styles := []string{"full", "long", "medium", "short"}
	rounds := 1
	if broad {
		rounds = 6
	}
	for range rounds {
		for _, name := range styles {
			spec := name + "/-"
			text := style(x.randomMoment(aDate), spec)
			readDate(text, spec)
			readDate(retyped(text), spec)
			readDate(text, pick(x, styles)+"/-")

			spec = "-/" + name
			text = style(x.randomMoment(aTime), spec)
			readTime(text, spec)
			readTime(retyped(text), spec)
			style(x.randomMoment(aDate|aTime|aPlace), pick(x, append(styles, "-"))+"/"+name)
			if broad {
				style(x.randomMoment(aDate|aTime), pick(x, styles)+"/"+name)
			}
		}
	}
	named := skeletons
	if !broad {
		named = []string{pick(x, skeletons), pick(x, skeletons), pick(x, skeletons), x.randomSkeleton()}
	} else {
		for range 20 {
			named = append(named, x.randomSkeleton())
		}
	}
	for _, skeleton := range named {
		m := x.randomMoment(pick(x, []int64{aDate | aTime, aDate | aTime | aPlace}))
		s.write("calendar.civil_format_fields", stdformat.HostFormatCivilFields(s.fr, s.locale, m.year, m.fields, skeleton), s.locale, m.year, m.fields, skeleton)
	}
	if !broad || s.data != "full" {
		return
	}
	for _, text := range dateTexts {
		readDate(text, pick(x, styles)+"/-")
		readDate(text, "short/-")
	}
	for _, text := range timeTexts {
		readTime(text, "-/"+pick(x, styles))
		readTime(text, "-/short")
	}
}

// orderedPieces are the pieces of the texts the collators compare: letters
// that a locale moves or contracts, with marks and without, each case, the
// scripts, Han ideographs of each block, digits, what is ignored, and code
// points with no weight of their own.
var orderedPieces = strings.Fields("a A b B c C ch Ch CH cs ccs d dz dž đ ð e E é É ê è f ff g gy h i I ı İ j k l ll Ll L·l lj m n N ng nj ny o O ö Ö œ ø q r rr s S sz ß ẞ t th u U ü v w x y Y z Z ž Ž å Å aa Aa AA æ Æ ä Ä ą č ć ç ñ Ñ š ş ș ő ű þ ə ʻ oʻ " +
	"а А б в г ґ е ё Ё ж и й і ї о ө у ў ы я α ά Α β ω ა ბ ա և א ב בּ ا آ أ إ ة ي ی ى ک ك ھ ہ ه پ چ گ क ख क्ष त्र ज्ञ क़ ड़ ং ৎ க் க ක ก ข เก แข โค ກ ເກ က ကျ က္ ខ្ ཀ ሀ 가 각 힣 ᄀ ᅡ ᆨ 가 が か ガ カ ｶ ゝ カー ー ㌀ ㎏ " +
	"一 丁 中 文 阿 啊 重 庆 𠀀 㐀 﨎 豈 龦 鿿 𪜀 ㄅ ㄆ ꀀ 𐐀 Ꭰꭰᏸ ̀ ́ ̈ ̧ ̨ ̣ ̛ ་ ྲ ཱི ྀ ः ् 0 1 2 9 10 010 00 100 ٣ ٣٤ १० ² ½ Ⅷ " +
	"- _ , . ; : ! ? ' \" ( ) [ ] / & # % + < = > | ~ $ € £ ¤ © ™ … — \u00ad \u200d \u2060 \u0378 \U000e0001 \ue000 \ufffd \uffff \ufffe 😀 👩‍💻")

// ordered is a text of a few pieces, half the time one near another text.
func (x *localeExport) ordered(near string) string {
	pieces := append([]string{" ", "\t", "\u00a0", ""}, orderedPieces...)
	switch x.rnd.Intn(6) {
	case 0:
		return strings.ToUpper(near)
	case 1:
		return near + pick(x, pieces)
	case 2:
		rs := []rune(near)
		at := x.rnd.Intn(len(rs) + 1)
		return string(rs[:at]) + pick(x, pieces) + string(rs[at:])
	}
	var b strings.Builder
	for range 1 + x.rnd.Intn(5) {
		b.WriteString(pick(x, pieces))
	}
	return b.String()
}

// order writes the cases of a locale's collators.
func (s site) order(broad bool) {
	collator := func(strength int64, numeric bool, caseFirst int64, ignorePunctuation bool) string {
		spec := stdformat.HostCollatorNew(s.locale, strength, numeric, caseFirst, ignorePunctuation)
		s.localeExport.write("collation.collator_new_raw", "", spec, s.locale, strength, numeric, caseFirst, ignorePunctuation)
		return spec
	}
	texts := func(spec, a, b string) {
		s.write("collation.collator_compare_raw", stdformat.HostCollatorCompare(s.fr, spec, a, b), spec, a, b)
		s.write("collation.collator_sort_key_raw", stdformat.HostCollatorSortKey(s.fr, spec, a), spec, a)
	}
	// A locale's own words are the names of its months.
	month := func() string {
		m := s.randomMoment(aDate)
		return stdformat.HostFormatCivilFields(s.fr, s.locale, m.year, m.fields, "LLLL")
	}
	spec, rounds := collator(3, false, 1, false), 3
	if broad {
		rounds = 40
	}
	for range rounds {
		a := s.ordered("")
		texts(spec, a, s.ordered(a))
		texts(spec, month(), month())
	}
	if !broad {
		return
	}
	for range 25 {
		spec := collator(1+s.rnd.Int63n(5), s.rnd.Intn(2) == 0, 1+s.rnd.Int63n(4), s.rnd.Intn(2) == 0)
		s.localeExport.write("collation.collator_inspect_raw", "", stdformat.HostCollatorInspect(spec), spec)
		for range 3 {
			a := s.ordered("")
			texts(spec, a, s.ordered(a))
		}
	}
}

// orders writes the cases of the collations a tag names, and of the texts
// that take the longest ways through a collator.
func (x *localeExport) orders() {
	for _, tag := range strings.Fields("zh zh-Hant zh-HK ja ko yue zh-u-co-stroke zh-u-co-zhuyin zh-u-co-unihan zh-u-co-gb2312 zh-u-co-pinyin zh-Hant-u-co-pinyin ja-u-co-unihan ko-u-co-search ko-u-co-searchjl " +
		"de-u-co-phonebk de-u-co-search de-AT-u-co-phonebk es-u-co-trad sv-u-co-trad fi-u-co-trad si-u-co-dict sv-u-co-eor en-u-co-emoji en-u-co-xxxx en-u-co-default en-u-co-standard de-u-co " +
		"en-u-ks-level1 en-u-ks-level2 en-u-ks-level3 en-u-ks-level4 en-u-ks-identic en-u-ks-x en-u-kn en-u-kn-true en-u-kn-false en-u-kn-yes da-u-kf-lower da-u-kf-upper da-u-kf-false en-u-kf-upper " +
		"th-u-ka-noignore en-u-ka-shifted fr-CA-u-ks-level2-kn-ka-shifted de-u-co-phonebk-kf-upper-kn da mt fr-CA hr sr hi ar he el") {
		for _, data := range []string{"full", "east"} {
			x.at(data, tag).order(true)
		}
	}
	long := []string{"", "a" + strings.Repeat("\u0300", 40), "a" + strings.Repeat("\u0301\u0323", 20) + "b", strings.Repeat("\u0308", 31), strings.Repeat("\u0301", 30) + "é", "é" + strings.Repeat("\u0327", 29) + "\u0344x",
		strings.Repeat("7", 300), strings.Repeat("0", 300) + "7", "x" + strings.Repeat("12", 254) + "y", "\u0fb2\u0f71\u0f80", "\u0fb2\u0334\u0f71\u0f80", "a\u0327\u030a", "a\u0301\u030a", "a\u0323\u030a\u0301", "c\u0327h", "c\u200dh", "\uac00\u0300\u11a8"}
	for _, tag := range []string{"en", "en-u-kn", "da", "sk", "vi-u-ks-identic", "fr-CA"} {
		s := x.at("full", tag)
		spec := stdformat.HostCollatorNew(tag, 3, false, 1, false)
		for _, a := range long {
			s.write("collation.collator_sort_key_raw", stdformat.HostCollatorSortKey(s.fr, spec, a), spec, a)
			b := pick(x, long)
			s.write("collation.collator_compare_raw", stdformat.HostCollatorCompare(s.fr, spec, a, b), spec, a, b)
		}
	}
	for _, spec := range []string{"", "en", "en;1", "en;x;true;y;true", "en;9;True;9;1"} {
		x.write("collation.collator_inspect_raw", "", stdformat.HostCollatorInspect(spec), spec)
	}
}
