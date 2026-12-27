package stdlocale_test

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"maps"
	"math"
	"math/rand"
	"os"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/cldrdata"
	"github.com/nomi-language/nomi/internal/cldrfull"
	"github.com/nomi-language/nomi/internal/stdformat"
	"github.com/nomi-language/nomi/internal/stdlibbindings"
	"github.com/nomi-language/nomi/internal/stdlocale"
	"github.com/nomi-language/nomi/rt"
)

// TestLocaleExport writes what the host functions of std/locale, and those
// that read the program's locale data (stdlibbindings.LocaleParts), answer to
// the file NOMI_LOCALE_EXPORT names, an absolute path, for the Rust engine's
// locale crate to answer the same (rust/nomi-locale/tests/cases.rs). Without
// the variable it is skipped.
//
// A line is one JSON object: the function's name, its arguments and its
// answer. A text is its bytes in base64, since a case may hold a control
// character, an Int is its text, a Float its bits in hexadecimal, and an
// Option is a list of none or one. A function that can fail answers a list
// of one, its value, or a longer one that says why. A function that reads
// the program's CLDR data names it: a line with a "bundle" gives that data
// first, as an image carries it. The generated cases are drawn from a fixed
// seed, so two runs write one file.
//
// No case has more than 12 attributes in a -u- extension or more than 12
// extensions (sortsInOrder): x/text sorts more of them with a sort that does
// not keep the order of equals, and the crate keeps it.
func TestLocaleExport(t *testing.T) {
	path := os.Getenv("NOMI_LOCALE_EXPORT")
	if path == "" {
		t.Skip("writes the locale functions' answers for the Rust engine; set NOMI_LOCALE_EXPORT to the file to write")
	}
	f, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	w := bufio.NewWriter(f)
	x := &localeExport{t: t, enc: json.NewEncoder(w), rnd: rand.New(rand.NewSource(20261227)),
		tables: readTextTables(t), counts: map[string]int{}, kinds: map[int64]int{}, seen: map[string]bool{}}
	x.subtags()
	x.programs()
	x.tagTexts()
	x.posix()
	x.fallbacks()
	x.negotiations()
	x.currencies()
	x.formatPrograms()
	x.formats()
	if err := w.Flush(); err != nil {
		t.Fatal(err)
	}

	parts := stdlibbindings.LocaleParts()
	for _, b := range stdlibbindings.Funcs() {
		_, reads := parts[b.Name]
		// The Rust engine has no messages yet, which std/phrase formats.
		reads = reads && !strings.HasPrefix(b.Name, "phrase/")
		if (reads || strings.HasPrefix(b.Name, "locale.")) && x.counts[b.Name] == 0 {
			t.Errorf("%s has no case", b.Name)
		}
	}
	total := 0
	for _, name := range slices.Sorted(maps.Keys(x.counts)) {
		t.Logf("%s: %d cases", name, x.counts[name])
		total += x.counts[name]
	}
	t.Logf("tags read by the kind of answer: %v", x.kinds)
	t.Logf("%d cases; check them with NOMI_LOCALE_CASES=%s cargo test --manifest-path rust/Cargo.toml -p nomi-locale", total, path)
}

type localeExport struct {
	t      *testing.T
	enc    *json.Encoder
	rnd    *rand.Rand
	tables textTables
	counts map[string]int
	kinds  map[int64]int
	// seen are the texts parsed, and tags the canonical tags they gave.
	seen map[string]bool
	tags []string
	// langs, scripts, regions and variants are every subtag there is.
	langs, scripts, regions, variants []string
	// data is each program's data, by the name its line gives it.
	data map[string]*cldrdata.Data
}

func (x *localeExport) line(v any) {
	if err := x.enc.Encode(v); err != nil {
		x.t.Fatal(err)
	}
}

// write writes a case. data names the program's data, "" for none.
func (x *localeExport) write(name, data string, want any, args ...any) {
	line := struct {
		Name string `json:"name"`
		Data string `json:"data,omitempty"`
		Args []any  `json:"args"`
		Want any    `json:"want"`
	}{name, data, []any{}, encoded(want)}
	for _, a := range args {
		line.Args = append(line.Args, encoded(a))
	}
	x.line(line)
	x.counts[name]++
}

func encoded(v any) any {
	switch v := v.(type) {
	case string:
		return []byte(v)
	case []string:
		out := [][]byte{}
		for _, s := range v {
			out = append(out, []byte(s))
		}
		return out
	case *string:
		if v == nil {
			return [][]byte{}
		}
		return [][]byte{[]byte(*v)}
	case rt.Bytes:
		return []byte(v)
	case rt.Int:
		return []byte(v.String())
	case float64:
		return fmt.Sprintf("%016x", math.Float64bits(v))
	case stdlocale.LocaleAttempt:
		return []any{[]byte(v.Value), v.Kind, []byte(v.Detail)}
	}
	return v
}

func pick[T any](x *localeExport, from []T) T { return from[x.rnd.Intn(len(from))] }

// letters calls f with each text of n letters.
func letters(n int, f func(string)) {
	if n == 0 {
		f("")
		return
	}
	letters(n-1, func(s string) {
		for c := 'a'; c <= 'z'; c++ {
			f(s + string(c))
		}
	})
}

// parse writes the cases of a text read as a tag: the parsing, and the parts
// of the text and of the tag it gives.
func (x *localeExport) parse(text string) {
	if x.seen[text] || !sortsInOrder(text) {
		return
	}
	x.seen[text] = true
	a := stdlocale.HostParse(text)
	x.kinds[a.Kind]++
	x.write("locale.locale_parse_raw", "", a, text)
	if a.Kind != stdlocale.KindOK {
		if x.rnd.Intn(50) == 0 {
			x.parts(text)
		}
		return
	}
	x.tags = append(x.tags, a.Value)
	if a.Value != text {
		x.parse(a.Value)
	}
	x.parts(text)
}

// sortsInOrder reports whether x/text keeps the order of equals when it sorts
// text's extensions and attributes: sort.Sort does up to 12 of them.
func sortsInOrder(text string) bool {
	extensions, attributes := 0, 0
	for _, subtag := range strings.FieldsFunc(text, func(r rune) bool { return r == '-' || r == '_' }) {
		switch len(subtag) {
		case 1:
			extensions++
			attributes = 0
		case 2:
			attributes = 0
		default:
			attributes++
		}
		if extensions > 12 || attributes > 12 {
			return false
		}
	}
	return true
}

func (x *localeExport) parts(tag string) {
	x.write("locale.locale_language", "", stdlocale.HostLanguage(tag), tag)
	x.write("locale.locale_script", "", stdlocale.HostScript(tag), tag)
	x.write("locale.locale_region", "", stdlocale.HostRegion(tag), tag)
}

// subtags parses every language, script, region and variant that could be
// one, and collects those that are.
func (x *localeExport) subtags() {
	known := func(list *[]string, prefix, subtag string) {
		x.parse(prefix + subtag)
		if stdlocale.HostParse(prefix+subtag).Kind == stdlocale.KindOK {
			*list = append(*list, subtag)
		}
	}
	for _, n := range []int{2, 3} {
		letters(n, func(s string) { known(&x.langs, "", s) })
		letters(n, func(s string) { known(&x.regions, "en-Latn-", strings.ToUpper(s)) })
	}
	// A language after a language, which replaces it.
	letters(3, func(s string) { x.parse("zh-" + s) })
	for n := range 1000 {
		known(&x.regions, "en-Latn-", fmt.Sprintf("%03d", n))
	}
	for _, code := range fourByteCodes(x.tables.language["script"]) {
		if code[0] >= 'A' && code[0] <= 'Z' {
			known(&x.scripts, "en-", code)
		}
	}
	for _, v := range slices.Sorted(maps.Keys(x.tables.language["variantIndex"].(map[string]any))) {
		known(&x.variants, "en-", v)
	}
	x.t.Logf("%d languages, %d scripts, %d regions, %d variants", len(x.langs), len(x.scripts), len(x.regions), len(x.variants))
}

// programs writes the CLDR data of several programs, and what the functions
// that take no tag answer in each.
func (x *localeExport) programs() {
	parts := cldrdata.PartParents | cldrdata.PartAvailable | cldrdata.PartCurrencyCodes
	listed := []string{"en", "pl", "pt-PT", "zh-Hant", "de-CH"}
	x.data = map[string]*cldrdata.Data{}
	for _, p := range []struct {
		name   string
		bundle []byte
	}{
		{"every", cldrfull.Bundle(nil, parts, nil)},
		{"sections", cldrfull.Bundle(nil, cldrdata.PartGrammar, nil)},
		{"listed", cldrfull.Bundle(listed, parts, nil)},
		{"formats", cldrfull.Bundle(listed, cldrdata.AllParts, nil)},
		{"listed parents", cldrfull.Bundle(listed, cldrdata.PartListedParents|cldrdata.PartAvailable, nil)},
		{"none listed", cldrfull.Bundle([]string{}, parts, nil)},
		{"browser", cldrdata.WithBuild(cldrfull.WebBundle(listed, []string{"en"}, parts|cldrdata.PartNumbers, nil), "b1")},
		{"empty", nil},
	} {
		x.program(p.name, p.bundle)
		fr := x.frame(p.name)
		x.write("locale.locale_available", p.name, stdlocale.HostAvailable(fr))
		x.write("locale.locale_loaded_raw", p.name, stdlocale.HostLoaded(fr))
	}
}

// program writes the data of the program named name.
func (x *localeExport) program(name string, bundle []byte) {
	d := cldrdata.Empty()
	if bundle != nil {
		var err error
		if d, err = cldrdata.Decode(bundle); err != nil {
			x.t.Fatal(err)
		}
	}
	x.data[name] = d
	x.line(map[string]any{"data": name, "bundle": append([]byte{}, bundle...)})
}

func (x *localeExport) frame(data string) *rt.Frame {
	d := x.data[data]
	return rt.NewFrame(cldrdata.WithStore(context.Background(), cldrdata.NewStore(d)))
}

// wholeTags are the tags of CLDR's locales, the grandfathered ones, those
// x/text has numbers for, each also with a region override, and hand-picked
// ones, well-formed and not.
func (x *localeExport) wholeTags() []string {
	var tags []string
	tags = append(tags, x.data["every"].Locales()...)
	tags = append(tags, slices.Sorted(maps.Keys(x.tables.language["grandfatheredMap"].(map[string]any)))...)
	for _, c := range x.tables.compact["coreTags"].([]any) {
		n := number(c)
		tag := "und"
		if lang := n >> 20; lang != 0 {
			code := fourByteCodes(x.tables.language["lang"])[lang]
			tag = strings.TrimRight(code[:3], "\x00")
			if code[3] != 0 {
				tag = code[:2]
			}
		}
		if script := n >> 12 & 0xff; script != 0 {
			tag += "-" + fourByteCodes(x.tables.language["script"])[script]
		}
		tags = append(tags, tag)
		if region := n & 0xfff; region >= 32 {
			tag += "-" + fourByteCodes(x.tables.language["regionISO"])[region-32][:2]
			tags = append(tags, tag, tag+"-u-rg-uszzzz", tag+"-u-rg-"+strings.ToLower(tag[len(tag)-2:])+"zzzz")
		}
	}
	return append(tags,
		"", "-", "--", "x", "x-", "x-a", "x-foo-bar", "X-Foo", "en-x", "en-x-", "en-x-a-b-c", "en-x-toolongsubtag",
		"en-", "-en", "en--US", "en-US-", " en", "en ", "en US", "e", "english", "toolongtag", "123", "12", "1a", "a1", "C", "POSIX",
		"en-1a", "en-1ab", "en-12", "en-1234", "en-US-GB", "en-US-Latn", "en-Latn-Cyrl", "en-u", "en-a", "en-a-b", "en-a-bc", "en-a-bbb-a-ccc",
		"zh-cmn", "zh-yue-HK", "zh-cmn-Hans-CN", "zh-yue-cmn", "zh-xxx", "sgn-ase", "ar-arb", "ar-afb-Latn",
		"root", "ROOT", "root-US", "und", "und-US", "und-Latn", "und-Latn-US", "und-x-foo", "und-Zzzz", "und-ZZ", "Zzzz", "en-Zzzz-ZZ", "mul", "zxx", "mis",
		"en-US-u-va-posix", "en-US-posix", "en-US-u-rg-uszzzz", "en-US-u-rg-gbzzzz", "en-US-u-rg-gbzzzz-foo", "en-US-u-rg-gb", "en-US-u-rg-ukzzzz",
		"en-US-u-rg-uszzzz-va-posix", "en-US-u-rg-gbzzzz-va-posix", "en-US-u-co-phonebk-rg-uszzzz", "en-US-u-rg-uszzzz-x-foo", "ca-ES-valencia-u-rg-eszzzz", "ca-ES-valencia-u-rg-frzzzz",
		"en-u-nu-latn-nu-latn", "en-u-nu-latn-nu-arab", "en-u-nu-latn-ca-buddhist", "en-u-attr", "en-u-foo-bar-ca-gregory", "en-u-ca", "en-u-ca-nu", "en-u-1-ca",
		"en-u-ca-buddhist-u-nu-latn", "en-t-de", "en-t-de-latn-de-1996-m0-true", "en-t-m0-true", "en-t-xx", "en-t-de-xxxx", "en-t-m0", "en-t", "en-b-foo-a-bar",
		"de-1996", "de-1996-1901", "de-1901-1996", "de-1996-1996", "de-1996-1901-u-co-phonebk", "de-1901-1901-u-co-phonebk", "sl-rozaj-biske-1994", "sl-1994-biske-rozaj", "de-foobar",
		"sh", "sh-Cyrl", "sh-RS", "sh-u-nu-latn", "mo", "mo-RO", "mo-x-foo", "iw", "in", "ji", "jw", "tl", "no", "nb", "nn", "no-bok", "NO_NYN", "en-BU", "en-DD", "en-UK", "en-YU", "en-SU", "en-Qaai",
		"eng", "eng-USA", "deu-DEU", "heb", "hbs", "scc", "en-840", "en-826", "en-999", "en-998", "en-001", "en-000",
		"en_US", "en_us", "EN-us", "EN_us", "zh_hant_hk", "_", "en_", "_US", "xx_YY", "en__US",
		"é", "en-é", "i-amũ", "i-ami\x00", "en-US\x00", "i-KlingoŮ", "日本", "en–US", "en\n", "İ", "i-tsu\u2028",
		strings.Repeat("a", 300), "en-x-"+strings.Repeat("abcdefgh-", 40)+"z", "en-u-"+strings.Repeat("abcdefgh-", 8)+"z", "en-"+strings.Join(x.variants, "-"),
	)
}

// tagTexts parses whole tags, each also in other cases and with more parts,
// and generated ones, some misspelled.
func (x *localeExport) tagTexts() {
	for _, tag := range x.wholeTags() {
		for _, text := range []string{tag, strings.ToLower(tag), strings.ToUpper(tag), strings.ReplaceAll(tag, "-", "_"), tag + "-u-nu-latn", tag + "-x-foo", tag + "-valencia"} {
			x.parse(text)
		}
	}
	for range 150_000 {
		tag := x.randomTag()
		x.parse(tag)
		if x.rnd.Intn(3) == 0 {
			x.parse(x.misspelled(tag))
		}
	}
}

// commonLangs are the languages of the generated tags half the time: those
// with entries of their own in the tables of matching, aliases and likely
// scripts.
var commonLangs = strings.Fields("en es pt zh ar sr sh hr bs hbs iw he in id mo ro no nb nn da sv de gsw lb fr br ca gl tl fil az uz pa ku ha ff " +
	"kk mn ms sd ug yue cmn nan arb arz und mul x-any ji yi jw jv aa ssy cjk tw ak dcc sw swc swh lv lvs et ekk ur hi ta te ru uk be ky tk")

func (x *localeExport) lang() string {
	if x.rnd.Intn(2) == 0 {
		return pick(x, commonLangs)
	}
	return pick(x, x.langs)
}

// randomTag is a tag whose parts are most often well-formed.
func (x *localeExport) randomTag() string {
	some := func(n int) bool { return x.rnd.Intn(n) == 0 }
	word := func(least, most int) string {
		const chars = "abcdefghijklmnopqrstuvwxyz0123456789"
		n := least + x.rnd.Intn(most-least+1)
		var b strings.Builder
		for range n {
			// Few letters, so that parts repeat.
			c := chars[x.rnd.Intn(len(chars))]
			if !some(4) {
				c = "abu1"[x.rnd.Intn(4)]
			}
			b.WriteByte(c)
		}
		return b.String()
	}
	core := func() []string {
		out := []string{x.lang()}
		if some(20) {
			out = append(out, pick(x, x.langs))
		}
		if some(3) {
			out = append(out, pick(x, x.scripts))
		}
		if some(2) {
			out = append(out, pick(x, x.regions))
		}
		if some(4) {
			for range 1 + x.rnd.Intn(3) {
				out = append(out, pick(x, x.variants))
			}
		}
		return out
	}
	parts := core()
	if some(60) {
		parts = nil
	}
	for some(2) && len(parts) < 40 {
		switch x.rnd.Intn(5) {
		case 0, 1:
			parts = append(parts, "u")
			for some(5) && len(parts) < 40 {
				parts = append(parts, word(3, 8))
			}
			for range x.rnd.Intn(4) {
				key := pick(x, []string{"nu", "ca", "co", "rg", "va", "sd", "rg", word(2, 2)})
				parts = append(parts, key)
				switch {
				case key == "rg" && !some(4):
					parts = append(parts, strings.ToLower(pick(x, x.regions))+"zzzz")
				case key == "va" && some(2):
					parts = append(parts, "posix")
				default:
					for range x.rnd.Intn(3) {
						parts = append(parts, word(3, 8))
					}
				}
			}
		case 2:
			parts = append(parts, "t")
			if some(2) {
				parts = append(parts, core()...)
			}
			for range x.rnd.Intn(3) {
				parts = append(parts, pick(x, []string{"m0", "k1", "s0", word(2, 2)}), word(3, 8))
			}
		case 3:
			parts = append(parts, word(1, 1), word(2, 8))
		case 4:
			parts = append(parts, "x", word(1, 8), word(1, 8))
		}
	}
	return strings.Join(parts, "-")
}

// misspelled is tag with a change in one or two places.
func (x *localeExport) misspelled(tag string) string {
	text := []rune(tag)
	for range 1 + x.rnd.Intn(2) {
		if len(text) == 0 {
			break
		}
		at := x.rnd.Intn(len(text))
		switch x.rnd.Intn(5) {
		case 0:
			text = slices.Delete(text, at, at+1)
		case 1:
			text = slices.Insert(text, at, '-')
		case 2:
			text[at] = pick(x, []rune("-_axuté0 9Zũ"))
		case 3:
			text = slices.Insert(text, at, text[x.rnd.Intn(len(text)):]...)
		case 4:
			text = text[:at]
		}
	}
	return string(text)
}

// posix reads POSIX values: each locale's, with codesets and modifiers.
func (x *localeExport) posix() {
	seen := map[string]bool{}
	write := func(value string) {
		if !seen[value] {
			seen[value] = true
			x.write("locale.locale_from_posix_raw", "", stdlocale.HostFromPosix(value), value)
		}
	}
	modifiers := []string{"", "@", "@euro", "@latin", "@LATIN", "@LATİN", "@cyrillic", "@Devanagari", "@valencia", "@latin@valencia", "@latin.UTF-8", "@latinK"}
	codesets := []string{"", ".", ".UTF-8", ".utf8", ".ISO-8859-1", ".a.b"}
	for _, name := range append(x.data["every"].Locales(), "", "C", "POSIX", "c", "posix", "C_US", "_", "_US", "en_", "xx", "xx_YY", "en_US_POSIX", "sr-Latn_RS",
		"not a locale", "iw_IL", "sh_YU", "no_NO", "é", "english", "i-klingon", "en_USA", "eng_840") {
		base := strings.ReplaceAll(name, "-", "_")
		for _, codeset := range codesets {
			for _, modifier := range modifiers {
				write(base + codeset + modifier)
			}
		}
		write(name)
	}
	for range 10_000 {
		value := x.lang() + "_" + pick(x, x.regions) + pick(x, codesets) + pick(x, modifiers)
		write(value)
		write(x.misspelled(value))
	}
}

// fallbacks walks each language's chain, bare and with a script and a region,
// and the chains of the tags the other cases gave.
func (x *localeExport) fallbacks() {
	write := func(data, tag string) {
		fr := x.frame(data)
		x.write("locale.locale_fallbacks", data, stdlocale.HostFallbacks(fr, tag), tag)
		if data != "every" {
			x.write("locale.locale_load_raw", data, stdlocale.HostLoad(fr, tag), tag)
		}
	}
	for _, lang := range x.langs {
		write("every", lang)
		write("every", lang+"-"+pick(x, x.regions))
		write("every", lang+"-"+pick(x, x.scripts)+"-"+pick(x, x.regions))
	}
	for _, lang := range commonLangs {
		for _, region := range x.regions {
			write("every", lang+"-"+region)
		}
		for _, script := range x.scripts {
			write("every", lang+"-"+script)
		}
	}
	for _, tag := range x.data["every"].Locales() {
		for _, data := range slices.Sorted(maps.Keys(x.data)) {
			write(data, tag)
		}
	}
	for range 40_000 {
		write(pick(x, []string{"every", "every", "browser", "empty"}), pick(x, x.tags))
	}
	for _, text := range []string{"", "not a locale", "xx", "en_US"} {
		write("every", text)
		write("browser", text)
	}
}

// negotiations matches generated lists. A quarter of a list is a tag of
// another part of it with a subtag changed, since close tags are what the
// rules decide between.
func (x *localeExport) negotiations() {
	write := func(requested, available []string, fallback string) {
		x.write("locale.locale_negotiate", "", stdlocale.HostNegotiate(requested, available, fallback), requested, available, fallback)
	}
	one := func() string {
		switch x.rnd.Intn(4) {
		case 0:
			return pick(x, x.tags)
		case 1:
			return pick(x, commonLangs)
		}
		tag := x.lang()
		if x.rnd.Intn(4) == 0 {
			tag += "-" + pick(x, []string{"Latn", "Cyrl", "Arab", "Hans", "Hant", "Hani", "Deva", pick(x, x.scripts)})
		}
		if x.rnd.Intn(3) > 0 {
			tag += "-" + pick(x, []string{"US", "GB", "AU", "CA", "IN", "001", "150", "419", "ES", "MX", "AR", "BR", "PT", "AO", "CN", "TW", "HK", "MO", "SG", "EG", "MA", "RS", pick(x, x.regions)})
		}
		return tag
	}
	canonical := func(tags []string) []string {
		out := []string{}
		for _, tag := range tags {
			if a := stdlocale.HostParse(tag); a.Kind == stdlocale.KindOK {
				out = append(out, a.Value)
			}
		}
		return out
	}
	list := func(most int, near []string) []string {
		var out []string
		for range x.rnd.Intn(most + 1) {
			tag := one()
			if len(near) > 0 && x.rnd.Intn(4) == 0 {
				lang, _, _ := strings.Cut(pick(x, near), "-")
				if _, rest, more := strings.Cut(tag, "-"); more {
					lang += "-" + rest
				}
				tag = lang
			}
			out = append(out, tag)
		}
		return out
	}

	// Each pair of languages the tables relate, both ways.
	code := func(id uint64) string {
		if offset := number(x.tables.language["langNoIndexOffset"]); id >= offset {
			n := id - offset
			return string([]byte{'a' + byte(n/676), 'a' + byte(n/26%26), 'a' + byte(n%26)})
		}
		c := fourByteCodes(x.tables.language["lang"])[id]
		if c[3] == 0 {
			return c[:3]
		}
		return c[:2]
	}
	pair := func(a, b string) {
		for _, p := range [][2]string{{a, b}, {b, a}} {
			write([]string{p[0]}, []string{p[1]}, "fallback")
			write([]string{p[0] + "-" + pick(x, x.regions)}, []string{"en-GB", p[1], p[1] + "-Latn", p[0] + "-Cyrl"}, "fallback")
		}
	}
	for _, m := range x.tables.match["matchLang"].([]any) {
		pair(code(field(m, "want")), code(field(m, "have")))
	}
	for _, a := range x.tables.language["AliasMap"].([]any) {
		pair(code(field(a, "From")), code(field(a, "To")))
	}
	every, _ := x.data["every"].Available()
	for _, tag := range every {
		write([]string{tag}, every, "fallback")
		write([]string{tag}, []string{"en", "es-419", "pt-PT", "zh-Hant", "sr-Latn", "ar", "nb"}, "en")
	}
	for i := range 150_000 {
		available := list(8, nil)
		requested := list(4, available)
		if i%10 > 0 {
			requested, available = canonical(requested), canonical(available)
		}
		write(requested, available, "fallback")
	}
	write(nil, []string{"en"}, "")
	write([]string{"en"}, nil, "xx")
}

func (x *localeExport) currencies() {
	digits := []int64{math.MinInt64, -1, 0, 2, 18, 19, math.MaxInt64}
	codes := x.data["every"].Currencies()
	for _, code := range codes {
		codes = append(codes, strings.ToLower(code), code+"X")
	}
	codes = append(codes, "", "E", "EU", "EURO", "BTC", "XXX", "XYZ", "ZZZ", "1AB", "A1", "ABCDEFGHIJKL", "ABCDEFGHIJKLM", "É", "EUR ", "EU-R", "eUR", "ABC:2")
	for _, data := range []string{"every", "formats", "empty"} {
		fr := x.frame(data)
		for _, code := range codes {
			for _, n := range digits {
				x.write("currency.currency_check", data, stdformat.HostCurrencyCheck(fr, code, rt.SmallInt(n)), code, n)
			}
			for _, text := range []string{code, code + ":", code + ":0", code + ":8", code + ":08", code + ":+8", code + ":-1", code + ":2:3", code + ":9223372036854775807", code + ":9223372036854775808", code + ":x"} {
				x.write("currency.currency_digits_of", data, stdformat.HostCurrencyDigitsOf(fr, text), text)
			}
		}
	}
}
