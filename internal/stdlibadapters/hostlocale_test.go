package stdlibadapters

import (
	"strings"

	"github.com/nomi-language/nomi/internal/cldrdata"
	"github.com/nomi-language/nomi/internal/cldrfull"
)

// hostLocaleTags are the locales the sample of localeCases is in: a comma and
// a dot for the point, other digits, lists and names, and no data of its own.
var hostLocaleTags = []string{"en", "de-CH", "ar-EG", "pl", "ja", "fr-CA", "und"}

// localeBundle is the locale data of the program the cases are of.
func localeBundle() []byte {
	return cldrfull.Bundle([]string{"en", "de-CH", "ar-EG", "pl", "ja"}, cldrdata.AllParts, nil)
}

// localeCases is the argument lists of the functions the Rust engine's locale
// crate answers. TestLocaleExport (internal/stdlocale) holds the crate to
// Go's answers. These are a few for each function, so that every kind of
// answer it has crosses the host layer: each LocaleAttempt, each
// NumberParseError, a date that is none, and a fault.
func (x *hostExport) localeCases() map[string][][]any {
	cases := map[string][][]any{}
	call := func(name string, args ...any) { cases[name] = append(cases[name], args) }
	texts := func(ss ...string) any {
		var items []any
		for _, s := range ss {
			items = append(items, s)
		}
		return rtList(items...)
	}
	each := func(name string, args ...string) {
		for _, a := range args {
			call(name, a)
		}
	}

	tags := []string{"en", "EN-us", "", "en_US", "zh_hant_hk", "not a tag", "xx", "en-XX", "de-1996", "sr-Latn-RS", "é", "en-u-nu-latn"}
	each("locale.locale_parse_raw", tags...)
	each("locale.locale_from_posix_raw", "en_US.UTF-8", "C", "", "de_DE@euro", "sr_RS@latin", "nothing at all", "pt_BR")
	for _, part := range []string{"language", "script", "region"} {
		each("locale.locale_"+part, "en", "sr-Latn-RS", "zh-Hant", "und")
	}
	each("locale.locale_fallbacks", "en-US", "zh-Hant-HK", "de-CH", "und")
	each("locale.locale_load_raw", "en", "fr", "de-CH")
	call("locale.locale_available")
	call("locale.locale_loaded_raw")
	call("locale.locale_negotiate", texts("fr-CA", "de"), texts("en", "de-CH", "fr"), "en")
	call("locale.locale_negotiate", texts("ja"), texts("en", "de"), "de")
	call("locale.locale_negotiate", texts(), texts(), "en")

	each("currency.currency_digits_of", "USD", "JPY", "POINTS:4", "POINTS:x", "ZZZ")
	for _, code := range []string{"USD", "usd", "POINTS", ""} {
		for _, digits := range []any{int64(-1), int64(2), int64(19), hBig("123456789012345678901234567890"), hBig("-123456789012345678901234567890")} {
			call("currency.currency_check", code, digits)
		}
	}

	truth := []any{true, false}
	for _, tag := range hostLocaleTags {
		l := loc(tag)
		call("plural.plural_cardinal_tags", l)
		call("plural.plural_ordinal_tags", l)
		for _, n := range []string{"0", "1", "2", "3", "11", "1.5", "1000000"} {
			call("plural.plural_cardinal_tag", l, n)
		}
		for _, n := range []any{int64(1), int64(2), int64(3), int64(11), int64(23)} {
			call("plural.plural_ordinal_tag", l, n)
		}
		for _, n := range []any{int64(0), int64(-1234), int64(1234567), hBig("-123456789012345678901234567890")} {
			call("int.int_format", l, n, x.pick(truth), int64(x.rnd.Intn(5)))
			call("calendar.relative_format_raw", l, n, int64(x.rnd.Intn(8)), x.pick(truth))
			call("duration.duration_format_raw", l, n, int64(1+x.rnd.Intn(3)))
		}
		for _, f := range []float64{0, -1234.5, 0.125, 1e21} {
			call("float.float_format", l, f, int64(0), int64(2), x.pick(truth))
			call("float.float_format_percent", l, f, int64(1))
		}
		for _, d := range []string{"0.00", "-12345.60", "0.5"} {
			call("decimal.decimal_format", l, d, int64(1), int64(3), x.pick(truth))
			call("decimal.decimal_format_percent", l, d, int64(0), int64(1))
			for display := range int64(5) {
				call("money/format.money_format_raw", l, d, "USD", int64(2), true, display, x.pick(truth))
				call("money/format.money_format_raw", l, d, "POINTS", int64(4), false, display, x.pick(truth))
			}
		}
		for _, text := range []string{"", " ", "1", "-1,234.5", "1.234,5", "1,2,3", "1 234", "abc", "12%", "12 %", "٣٫٥", "1e5", strings.Repeat("9", 400)} {
			for _, name := range []string{"int.int_parse_in", "float.float_parse_in", "float.float_parse_percent_in", "decimal.decimal_parse_in", "decimal.decimal_parse_percent_in"} {
				call(name, text, l, x.pick(truth))
			}
		}
		for _, text := range []string{"$1.50", "1,50 $", "€5", "1.505", "USD 3", "", "one", "$1,2,3.00", "1"} {
			for _, lenient := range truth {
				call("money/format.money_parse_raw", text, l, "USD", int64(2), true, lenient)
			}
		}
		for style := int64(1); style <= 3; style++ {
			call("strings.join_list_raw", l, texts("a", "b", "c"), style, 1+style%3)
			call("strings.join_list_raw", l, texts("a", "b"), style, style)
		}
		call("strings.join_list_raw", l, texts(), int64(1), int64(1))

		moment := func(has int64) any {
			return rtList(int64(10), int64(20), int64(21), int64(5), int64(7), int64(123456789), int64(7200), has)
		}
		for _, style := range []string{"full", "long", "medium", "short"} {
			call("calendar.civil_format_style", l, int64(2026), moment(1), style+"/-")
			call("calendar.civil_format_style", l, hBig("-123456789012345678901"), moment(7), style+"/"+style)
			for _, text := range []string{"10/20/2026", "20.10.2026", "2026/10/20", "13/13/13", "2/30/2026", "October 20, 2026", ""} {
				call("calendar.date_parse_style", text, l, style+"/-", x.pick(truth))
			}
			for _, text := range []string{"9:05 PM", "21:05:07", "21:05", "24:00", "25:61", "", "下午9:30"} {
				call("calendar.time_parse_style", text, l, "-/"+style, x.pick(truth))
			}
		}
		for _, skeleton := range []string{"yMMMd", "jm", "yMMMMEEEEdjms", "GyM"} {
			call("calendar.civil_format_fields", l, int64(2026), moment(3), skeleton)
		}

		for strength := int64(1); strength <= 5; strength++ {
			numeric, first, ignore := x.pick(truth), int64(x.rnd.Intn(3)), x.pick(truth)
			call("collation.collator_new_raw", l, strength, numeric, first, ignore)
			spec := x.told("collation.collator_new_raw", l, strength, numeric, first, ignore)
			call("collation.collator_inspect_raw", spec)
			for _, pair := range [][2]string{{"a", "B"}, {"résumé", "resume"}, {"ä", "z"}, {"item 10", "item 9"}, {"x", "x"}, {"中文", "日本"}} {
				call("collation.collator_compare_raw", spec, pair[0], pair[1])
				call("collation.collator_sort_key_raw", spec, pair[0])
			}
		}
	}

	huge := hBig("1" + strings.Repeat("0", 30))
	call("int.int_format", loc("en"), int64(1), true, huge)
	call("float.float_format", loc("en"), 1.0, int64(2), int64(1), true)
	call("float.float_format_percent", loc("en"), 1.0, int64(-1))
	call("decimal.decimal_format", loc("en"), "1", int64(-1), huge, true)
	call("decimal.decimal_format_percent", loc("en"), "1", huge, int64(2))
	return cases
}
