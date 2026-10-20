// Package stdmessageformat is std/messageformat's host implementation: it
// formats a message's compiled table (mf2.Table) in a locale with its
// arguments, over the program's CLDR data (stdlocale.Data): the locale's
// plural rules select a variant and its number symbols and patterns write
// the numbers (stdformat.Number).
//
// The text is the requested locale's when the table has one, else the
// nearest of its CLDR parents' (stdlocale.Fallbacks), else the source
// locale's. Two pseudo-locales need no catalog: `en-XA` shows the source
// text accented, bracketed and padded a third longer, and `ar-XB` shows it
// mirrored right to left, as Android's pseudo-locales do.
//
// A noun argument (mf2.NounTable) is written and selected in the locale of
// the message's text: its forms and gender there, or in the nearest locale
// on that locale's chain that translates the noun, else the source's.
package stdmessageformat

import (
	"strconv"
	"strings"

	"golang.org/x/text/language"

	"github.com/nomi-language/nomi/internal/cldrdata"
	"github.com/nomi-language/nomi/internal/mf2"
	"github.com/nomi-language/nomi/internal/stdformat"
	"github.com/nomi-language/nomi/internal/stdlocale"
	"github.com/nomi-language/nomi/internal/stdplural"
	"github.com/nomi-language/nomi/rt"
)

// The pseudo-locales.
const (
	PseudoAccents = "en-XA"
	PseudoMirror  = "ar-XB"
)

// Fallback is what a table that does not decode formats to: MessageFormat
// 2's fallback representation of a message it cannot format.
const Fallback = "{\ufffd}"

// The argument kinds std/message's Argument.kind writes.
const (
	argInt = iota
	argFloat
	argDecimal
	argString
	argVariant
	argLocalized
	argNoun
	argList
	argDate
)

// FFIFormat is `messageformat.format`.
func FFIFormat(fr *rt.Frame, table, locale string, kinds []int64, numbers, keys, texts []string) string {
	return Format(stdlocale.Data(fr), table, locale, kinds, numbers, keys, texts)
}

// Format formats table in locale over d.
func Format(d *cldrdata.Data, table, locale string, kinds []int64, numbers, keys, texts []string) string {
	t, err := mf2.DecodeTable(table)
	if err != nil {
		// Not a table a `message` declaration wrote (`message.compiled`
		// called by hand): MessageFormat 2's fallback for a message it
		// cannot format, as formatting never fails.
		return Fallback
	}
	pseudo := ""
	if locale == PseudoAccents || locale == PseudoMirror {
		pseudo = locale
	}
	textLocale := t.Source
	numberLocale := locale
	if pseudo != "" {
		numberLocale = t.Source
	} else {
		for _, tag := range stdlocale.Fallbacks(d, locale) {
			if _, ok := t.Texts[tag]; ok {
				textLocale = tag
				break
			}
		}
	}
	_, m, err := mf2.TableMessage(table, textLocale)
	if err != nil {
		return Fallback
	}
	args := make(map[string]mf2.Value, len(t.Params))
	for i, name := range t.Params {
		if i >= len(kinds) {
			break
		}
		args[name] = value(kinds[i], numbers[i], keys[i], texts[i])
	}
	env := &environment{d: d, locale: numberLocale, text: textLocale, pseudo: pseudo}
	env.plurals = pluralLocale(d, numberLocale, textLocale)
	env.rtl = pseudo == PseudoMirror || pseudo == "" && RightToLeft(locale)
	out := mf2.Format(m, args, env)
	if pseudo == PseudoAccents {
		out = "[" + out + pad(out) + "]"
	}
	return out
}

func value(kind int64, number, key, text string) mf2.Value {
	v := mf2.Value{Number: number, Key: key, Text: text}
	switch kind {
	case argInt:
		v.Kind = mf2.KindInt
	case argFloat:
		v.Kind = mf2.KindFloat
		if f, err := strconv.ParseFloat(number, 64); err == nil {
			v.Number = strconv.FormatFloat(f, 'f', -1, 64)
		}
	case argDecimal:
		v.Kind = mf2.KindDecimal
	case argString:
		v.Kind = mf2.KindString
	case argVariant:
		v.Kind = mf2.KindEnum
	case argNoun:
		v.Kind = mf2.KindNoun
	case argList:
		v.Kind = mf2.KindList
	case argDate:
		v.Kind = mf2.KindDate
	default:
		v.Kind = mf2.KindOther
	}
	return v
}

type environment struct {
	d *cldrdata.Data
	// locale writes numbers, text is the locale of the message's text,
	// which nouns are written in, and plurals the locale whose rules select
	// its plural categories (pluralLocale).
	locale, text, plurals string
	pseudo                string
	rtl                   bool
}

// pluralLocale is the locale whose plural rules select a text in text read
// in locale: the reader's, when the text is its own language's (pt read in
// pt-PT selects by pt-PT's rules), else the text's, whose arms are keyed by
// its own language's categories (English read in an unlisted French).
func pluralLocale(d *cldrdata.Data, locale, text string) string {
	for _, tag := range stdlocale.Fallbacks(d, locale) {
		if tag == text {
			return locale
		}
	}
	return text
}

// FFINoun is `messageformat.noun_raw`: the noun table's nominative for one
// thing in locale, which a noun's Localize writes.
func FFINoun(fr *rt.Frame, table, locale string) string {
	return Noun(stdlocale.Data(fr), table, locale)
}

// Noun writes the noun table's nominative for one thing in locale over d.
func Noun(d *cldrdata.Data, table, locale string) string {
	t, err := mf2.DecodeNoun(table)
	if err != nil {
		return Fallback
	}
	env := &environment{d: d, locale: locale, text: locale, plurals: locale}
	if locale == PseudoAccents || locale == PseudoMirror {
		env.pseudo, env.locale, env.text, env.plurals = locale, t.Source, t.Source, t.Source
	}
	env.rtl = env.pseudo == PseudoMirror || env.pseudo == "" && RightToLeft(locale)
	out := env.Noun(table, mf2.Nominative, "1")
	if env.pseudo == PseudoAccents {
		out = "[" + out + pad(out) + "]"
	}
	return out
}

// nounLocale is the locale whose forms of t a text in e.text writes: the
// nearest on its chain that translates t, else the source.
func (e *environment) nounLocale(t *mf2.NounTable) string {
	if e.pseudo == "" {
		for _, tag := range stdlocale.Fallbacks(e.d, e.text) {
			if tag == t.Source {
				break
			}
			if _, ok := t.Forms[tag]; ok {
				return tag
			}
		}
	}
	return t.Source
}

func (e *environment) Noun(noun, kase, count string) string {
	t, err := mf2.DecodeNoun(noun)
	if err != nil {
		return Fallback
	}
	at := e.nounLocale(t)
	// The compiler holds every noun to every case a text asks for; a form
	// that is not there (a noun table made by hand) is written as the
	// locale's nominative, else the source's.
	for _, try := range [][2]string{{at, kase}, {at, mf2.Nominative}, {t.Source, kase}, {t.Source, mf2.Nominative}} {
		if m, ok := mf2.NounForm(noun, try[0], try[1]); ok {
			n := mf2.Value{Kind: mf2.KindInt, Number: count}
			n.Text = e.Number(count, mf2.NumberFormat{Grouping: "auto", MinInteger: 1, MaxFraction: -1})
			form := *e
			form.plurals = pluralLocale(e.d, e.locale, try[0])
			return mf2.Format(m, map[string]mf2.Value{mf2.NounParam: n}, &form)
		}
	}
	return Fallback
}

func (e *environment) Gender(noun string) string {
	t, err := mf2.DecodeNoun(noun)
	if err != nil {
		return ""
	}
	return t.Genders[e.nounLocale(t)]
}

func (e *environment) Plural(n string, ordinal bool) string {
	return stdplural.Rules(e.d, e.plurals, ordinal).CategoryOf(n)
}

func (e *environment) Number(n string, f mf2.NumberFormat) string {
	return stdformat.Number(e.d, e.locale, n, f.Percent, f.Grouping, f.MinInteger, f.MinFraction, f.MaxFraction)
}

func (e *environment) RTL() bool { return e.rtl }

func (e *environment) Text(s string) string {
	switch e.pseudo {
	case PseudoAccents:
		return accented(s)
	case PseudoMirror:
		if s == "" {
			return s
		}
		return "‮" + s + "‬"
	}
	return s
}

// rtlScripts are the scripts written right to left.
var rtlScripts = map[string]bool{
	"Arab": true, "Hebr": true, "Thaa": true, "Syrc": true, "Nkoo": true, "Adlm": true,
	"Rohg": true, "Mand": true, "Samr": true, "Mend": true, "Yezi": true,
}

// RightToLeft reports whether locale is written right to left: its script,
// written or the likeliest for its language, is.
func RightToLeft(locale string) bool {
	t, err := language.Parse(locale)
	if err != nil {
		return false
	}
	s, _ := t.Script()
	return rtlScripts[s.String()]
}

// accents gives each ASCII letter the accented form Android's en-XA uses.
var accents = map[rune]rune{
	'a': 'å', 'b': 'ƀ', 'c': 'ç', 'd': 'ð', 'e': 'é', 'f': 'ƒ', 'g': 'ĝ', 'h': 'ĥ', 'i': 'î', 'j': 'ĵ',
	'k': 'ķ', 'l': 'ļ', 'm': 'ɱ', 'n': 'ñ', 'o': 'ö', 'p': 'þ', 'q': 'ǫ', 'r': 'ŕ', 's': 'š', 't': 'ţ',
	'u': 'û', 'v': 'ṽ', 'w': 'ŵ', 'x': 'ẋ', 'y': 'ý', 'z': 'ž',
	'A': 'Å', 'B': 'Ɓ', 'C': 'Ç', 'D': 'Ð', 'E': 'É', 'F': 'Ƒ', 'G': 'Ĝ', 'H': 'Ĥ', 'I': 'Î', 'J': 'Ĵ',
	'K': 'Ķ', 'L': 'Ļ', 'M': 'Ṁ', 'N': 'Ñ', 'O': 'Ö', 'P': 'Þ', 'Q': 'Ǫ', 'R': 'Ŕ', 'S': 'Š', 'T': 'Ţ',
	'U': 'Û', 'V': 'Ṽ', 'W': 'Ŵ', 'X': 'Ẋ', 'Y': 'Ý', 'Z': 'Ž',
}

func accented(s string) string {
	var b strings.Builder
	for _, r := range s {
		if a, ok := accents[r]; ok {
			r = a
		}
		b.WriteRune(r)
	}
	return b.String()
}

// padWords lengthen en-XA's text, as translations into longer languages
// do.
var padWords = []string{"one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"}

// pad is about a third of out's length in words, with a space before.
func pad(out string) string {
	want := (len([]rune(out)) + 2) / 3
	var b strings.Builder
	for i := 0; b.Len() < want; i++ {
		b.WriteString(" " + padWords[i%len(padWords)])
	}
	return b.String()
}
