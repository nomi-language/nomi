package stdlibadapters

import (
	"errors"
	"fmt"
	"math"
	"math/big"
	"sort"
	"strconv"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/hostadapt"
	// Every locale's CLDR data, which an adapter called with no frame reads
	// (cldrdata.Default).
	_ "github.com/nomi-language/nomi/internal/cldrfull"
	"github.com/nomi-language/nomi/internal/stdlibbindings"
	"github.com/nomi-language/nomi/rt"
)

// THE PARITY SUITE: every generated adapter for a Funcs row against the
// outcomes a reflective marshaler produced for the same argument sets
// (testdata/funcs.golden, 698 lines).
//
// A marshaler error is recorded as `error <text>`. The adapters agreed with
// every line when it was taken (same dynamic types, qualified record names,
// variants and fields; a failure by its text).
//
// An outcome is the RtFuncs suite's canonical text (canonText) or, for a
// failure, the error's text: the same dynamic types, the same QUALIFIED record
// names (which rt.Equal does not check), the same variants, fields by name,
// Float by bits. shapeOnly stops at types and names, for a host function
// whose answer is not a function of its operands (OS entropy, a fresh
// handle). Two answers are recorded by shape or masked where the marshaler
// and the adapter were once compared exactly, because each run starts its own
// server: Server.addr (the port), and a Date header the Go server generated
// itself, which reads `<server date>`.
//
// Each adapter runs TWICE per argument set: once over records laid out by
// NAME (rtbuild_test.go), which exercise the adapters' by-name slow path, and
// once over records re-laid onto the adapters' own descriptors, which
// exercise the by-offset fast path an engine that links descriptors takes.
// Both must answer the recorded outcome.
//
// Regenerating the recording is not a way to make this pass: the marshaler
// no longer exists. NOMI_UPDATE_HOST_GOLDEN rewrites it from the adapters, for
// a deliberate change of behavior.

const funcsGoldenPath = "testdata/funcs.golden"

var testEnv hostadapt.Env

type argSet struct {
	args      []any
	shapeOnly bool
}

func i(n int64) any  { return n }
func s(v string) any { return v }
func strs(v ...string) any {
	items := make([]any, len(v))
	for k, x := range v {
		items[k] = x
	}
	return rtList(items...)
}

func intList(v ...int64) any {
	items := make([]any, len(v))
	for k, x := range v {
		items[k] = x
	}
	return rtList(items...)
}

// cartItems is a phrase table (mf2.Table) as a `phrase` declaration's
// function holds it.
const bookNoun = `{"name": "shop.book", "source": "en", "genders": {"pl": "feminine"}, "forms": {"en": {"nominative": ".input {$count :integer}\n.match $count\none {{book}}\n* {{books}}"}, "pl": {"nominative": ".input {$count :integer}\n.match $count\none {{książka}}\nfew {{książki}}\nmany {{książek}}\n* {{książki}}"}}}`

const cartItems = `{"name": "shop.cart_items", "params": [{"name": "count", "kind": 1, "type": "Int", "localize": true}], "source": "en", "texts": {"en": ".input {$count :integer}\n.match $count\none {{{$count} item}}\n* {{{$count} items}}", "pl": ".input {$count :integer}\n.match $count\none {{{$count} produkt}}\nfew {{{$count} produkty}}\nmany {{{$count} produktów}}\n* {{{$count} produktu}}"}}`

func record(name string, kv ...any) *rt.Record {
	pairs := make([]any, 0, len(kv))
	for k := 0; k < len(kv); k += 2 {
		v := kv[k+1]
		if n, isInt := v.(int); isInt {
			v = int64(n)
		}
		pairs = append(pairs, kv[k], v)
	}
	return rb.Struct(name, pairs...)
}

func date(y, m, d int) any { return record("calendar.Date", "year", y, "month", m, "day", d) }
func clock(h, m, sec, ns int) any {
	return record("calendar.Time", "hour", h, "minute", m, "second", sec, "nanosecond", ns)
}
func naive(y, mo, d, h, mi, sec, ns int) any {
	return record("calendar.NaiveDateTime", "year", y, "month", mo, "day", d, "hour", h, "minute", mi, "second", sec, "nanosecond", ns)
}
func offsetDT(nanos int64, offsetSeconds int) any {
	return record("calendar.OffsetDateTime", "instant_nanos", nanos, "offset_seconds", offsetSeconds)
}
func zoned(nanos int64, zone string) any {
	return record("calendar.DateTime", "instant_nanos", nanos, "zone", zone)
}

func sets(argLists ...[]any) []argSet {
	out := make([]argSet, len(argLists))
	for k, a := range argLists {
		out[k] = argSet{args: a}
	}
	return out
}

func a(v ...any) []any { return v }

// calendarCases covers every calendar binding. The values sit on the rule
// edges the adapter's conversions could get wrong without changing a
// calendar answer: leap days, month ends, DST gaps and folds, negative and
// large instants, unknown zones, and malformed text.
func calendarCases() map[string][]argSet {
	// 10^30 is a year past int64, which a Date holds as any other.
	farYear := rt.IntFromBig(new(big.Int).Exp(big.NewInt(10), big.NewInt(30), nil))
	dates := []any{date(2024, 2, 29), date(2026, 1, 31), date(1, 1, 1), date(9999, 12, 31),
		record("calendar.Date", "year", farYear, "month", int64(2), "day", int64(29)), date(-1, 12, 31)}
	times := []any{clock(0, 0, 0, 0), clock(23, 59, 59, 999_999_999), clock(12, 30, 15, 500)}
	naives := []any{naive(2026, 3, 8, 2, 30, 0, 0), naive(2024, 2, 29, 23, 59, 59, 999_999_999), naive(2026, 11, 1, 1, 30, 0, 0),
		record("calendar.NaiveDateTime", "year", farYear, "month", int64(7), "day", int64(4), "hour", int64(12),
			"minute", int64(0), "second", int64(0), "nanosecond", int64(0))}
	// 2^70 nanoseconds is the year 39381, past the 64 bits Go's UnixNano
	// counts, which an OffsetDateTime and a DateTime hold.
	past64 := rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 70))
	offsets := []any{offsetDT(1_700_000_000_000_000_000, 19800), offsetDT(0, -18000), offsetDT(-1_000_000_000_000_000_000, 0),
		record("calendar.OffsetDateTime", "instant_nanos", past64, "offset_seconds", int64(3600))}
	zones := []any{
		zoned(1_700_000_000_000_000_000, "America/New_York"),
		zoned(0, "UTC"),
		zoned(1_741_417_200_000_000_000, "America/New_York"), // 2026-03-08, the spring-forward day
		zoned(-1_000_000_000_000_000_000, "Europe/London"),
		zoned(1_700_000_000_000_000_000, "Asia/Kolkata"),
		record("calendar.DateTime", "instant_nanos", past64, "zone", "America/New_York"),
	}
	// 2^70 of any unit is past what int64 counts and past every year a
	// Date once held.
	ns := []any{i(0), i(1), i(-1), i(12), i(1000), i(1 << 40), past64}

	unary := func(xs []any) []argSet {
		out := make([]argSet, len(xs))
		for k, x := range xs {
			out[k] = argSet{args: a(x)}
		}
		return out
	}
	withN := func(xs []any) []argSet {
		var out []argSet
		for _, x := range xs {
			for _, n := range ns {
				out = append(out, argSet{args: a(x, n)})
			}
		}
		return out
	}
	pairs := func(xs []any) []argSet {
		var out []argSet
		for _, x := range xs {
			for _, y := range xs {
				out = append(out, argSet{args: a(x, y)})
			}
		}
		return out
	}
	texts := func(v ...string) []argSet {
		out := make([]argSet, len(v))
		for k, x := range v {
			out[k] = argSet{args: a(s(x))}
		}
		return out
	}

	c := map[string][]argSet{
		"Date.days_between":            pairs(dates),
		"Date.to_string":               unary(dates),
		"Time.to_string":               unary(times),
		"NaiveDateTime.to_date":        unary(naives),
		"NaiveDateTime.to_time":        unary(naives),
		"NaiveDateTime.to_string":      unary(naives),
		"OffsetDateTime.to_string":     unary(offsets),
		"OffsetDateTime.to_naive":      unary(offsets),
		"DateTime.to_string":           unary(zones),
		"DateTime.to_offset":           unary(zones),
		"calendar.zoned_offset_nanos":  unary(zones),
		"calendar.date_add_days":       withN(append(dates[:2:2], dates[4])),
		"calendar.date_add_months":     withN(append(dates[:2:2], dates[4])),
		"calendar.date_add_years":      withN(append(dates[:2:2], dates[4])),
		"calendar.time_add_nanos":      withN(times),
		"calendar.naive_add_days":      withN(naives),
		"calendar.naive_add_months":    withN(naives),
		"calendar.naive_add_nanos":     withN(naives),
		"calendar.naive_add_years":     withN(naives),
		"calendar.naive_between_nanos": pairs(naives),
		"calendar.offset_add_months":   withN(offsets),
		"calendar.offset_add_years":    withN(offsets),
		"calendar.date_new_raw": sets(
			a(i(2026), i(5), i(4)), a(i(2024), i(2), i(29)), a(i(2023), i(2), i(29)),
			a(i(2026), i(2), i(30)), a(i(2026), i(13), i(1)), a(i(0), i(0), i(0)),
			a(farYear, i(2), i(29)), a(i(-1), i(2), i(29)), a(i(2026), past64, i(1))),
		"calendar.naive_new_exact_raw": sets(
			a(i(2026), i(5), i(4), i(12), i(30), i(0), i(0)),
			a(i(2026), i(5), i(4), i(24), i(0), i(0), i(0)),
			a(i(2024), i(2), i(29), i(23), i(59), i(59), i(999_999_999)),
			a(i(2026), i(5), i(4), i(1), i(2), i(3), i(1_000_000_000)),
			a(farYear, i(5), i(4), i(1), i(2), i(3), i(0))),
		"calendar.date_parse_raw": texts("2026-05-04", "2024-02-29", "2023-02-29", "bad", "",
			"+1000000000000000000000000000000-02-29", "-000001-12-31", "10000-01-01", "-000000-01-01", "999-01-01"),
		"calendar.time_parse_raw":   texts("12:34:56.789", "00:00", "25:00:00", "12:61:00", "x"),
		"calendar.naive_parse_raw":  texts("2026-03-08T02:30:00", "2026-03-08T02:30:00.5", "2026-03-08 02:30", "nope"),
		"calendar.offset_parse_raw": texts("2026-03-08T02:30:00+05:30", "2026-03-08T02:30:00Z", "2026-03-08T02:30:00", "2026-03-08T02:30:00+25:00"),
		"calendar.zoned_parse_raw": texts("2026-03-08T02:30:00-05:00[America/New_York]", "2026-06-15T12:00:00+01:00[Europe/London]",
			"2026-06-15T12:00:00+01:00[Mars/Olympus]", "2026-06-15T12:00:00"),
		"calendar.offset_with_offset_raw": sets(
			a(naives[0], i(19800)), a(naives[1], i(-18000)), a(naives[2], i(90_000)), a(naives[0], i(1))),
		"calendar.offset_from_instant_nanos": sets(
			a(i(1_700_000_000_000_000_000), i(19800)), a(i(0), i(0)), a(i(-1), i(-3600)),
			// An instant past 64 bits of nanoseconds, the year 39381.
			a(rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 70)), i(0)),
			// The year 40170248388634, past 64 bits of seconds.
			a(rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 100)), i(0))),
		"calendar.zoned_from_instant_in_raw": sets(
			a(i(1_700_000_000_000_000_000), s("America/New_York")), a(i(0), s("UTC")), a(i(0), s("Mars/Olympus")),
			a(rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 70)), s("UTC")),
			a(rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 100)), s("America/New_York"))),
		"calendar.offset_add_nanos": sets(
			a(offsets[0], i(3_600_000_000_000)), a(offsets[1], i(-1)),
			a(offsets[0], rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 70))),
			a(offsets[0], rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 100)))),
		"calendar.zoned_add_nanos": sets(
			a(zones[0], i(3_600_000_000_000)), a(zones[1], i(-1)),
			a(zones[0], rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 70))),
			a(zones[0], rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 100)))),
		"calendar.zoned_with_zone_raw": sets(
			a(zones[0], s("Asia/Tokyo")), a(zones[1], s("America/Los_Angeles")), a(zones[0], s("Mars/Olympus"))),
		// The machine's zone, under the TZ the suite sets.
		"calendar.local_zone_raw": sets(a()),
	}
	var inZone []argSet
	for _, n := range naives {
		for _, mode := range []int64{0, 1, 2, 3} {
			inZone = append(inZone, argSet{args: a(n, s("America/New_York"), i(mode))})
		}
		inZone = append(inZone, argSet{args: a(n, s("Mars/Olympus"), i(0))})
	}
	c["calendar.zoned_in_zone_raw"] = inZone
	// A DateTime whose zone the tzdb does not carry cannot be built by a
	// program, and the Go side traps on it. The trap is a panic, so it is the
	// population on which the FAILURE texts are compared.
	unknownZone := zoned(0, "Mars/Olympus")
	for _, unit := range []string{"years", "months", "days", "hours", "minutes", "seconds", "milliseconds", "microseconds", "nanoseconds"} {
		c["calendar.zoned_add_"+unit] = withN(append(zones[:3:3], unknownZone))
	}
	for _, acc := range []string{"year", "month", "day", "hour", "minute", "second", "nanosecond"} {
		c["OffsetDateTime."+acc] = unary(offsets)
		c["DateTime."+acc] = unary(append(zones[:len(zones):len(zones)], unknownZone))
	}
	return c
}

func randomCases() map[string][]argSet {
	return map[string][]argSet{
		"random.between_state": sets(a(i(1), i(0), i(9)), a(i(123456789), i(0), i(0)), a(i(-5), i(0), i(999)),
			a(i(math.MaxInt64), i(0), i(math.MaxInt64-1)), a(i(7), i(1), i(0)),
			a(i(1), i(math.MinInt64), i(math.MaxInt64)), a(i(1), i(-5), i(math.MaxInt64)),
			a(i(42), i(math.MinInt64), i(0)), a(i(42), i(math.MaxInt64), i(math.MaxInt64))),
		"random.unit_float_state": sets(a(i(1)), a(i(42)), a(i(-1)), a(i(math.MinInt64))),
		"random.os_state":         {{args: a(), shapeOnly: true}},
		"random.secure_bytes":     {{args: a(i(0))}, {args: a(i(16)), shapeOnly: true}},
	}
}

func localeCases() map[string][]argSet {
	tags := sets(a(s("pt-BR")), a(s("zh-Hant-HK")), a(s("es-419")), a(s("und")), a(s("en-US-u-nu-latn")))
	return map[string][]argSet{
		"locale.locale_parse_raw": sets(a(s("EN-us")), a(s("iw")), a(s("pt_BR")), a(s("")), a(s("en--US")),
			a(s("xx")), a(s("zh-hant-hk"))),
		"locale.locale_from_posix_raw": sets(a(s("pl_PL.UTF-8")), a(s("en_US@euro")), a(s("C")), a(s("POSIX")),
			a(s("sr_RS@latin")), a(s("")), a(s("not a locale"))),
		"locale.locale_language":  tags,
		"locale.locale_script":    tags,
		"locale.locale_region":    tags,
		"locale.locale_fallbacks": append(tags, sets(a(s("es-MX")), a(s("en-150")), a(s("zh-TW")))...),
		"locale.locale_negotiate": sets(a(strs("pl-PL"), strs("en", "pl", "es"), s("en")),
			a(strs("de", "es-MX"), strs("en", "pl", "es"), s("en")), a(strs("ja"), strs("en", "pl"), s("en")),
			a(strs(), strs("en"), s("pl")), a(strs("pl"), strs(), s("en"))),
	}
}

// loc is a std/locale `Locale`, which the plural and formatting rows take
// as itself.
func loc(tag string) any { return rb.Distinct("locale.Locale", tag) }

func pluralCases() map[string][]argSet {
	locales := sets(a(loc("en")), a(loc("pl")), a(loc("ar")), a(loc("ja")), a(loc("pt-PT")), a(loc("und")))
	return map[string][]argSet{
		"plural.plural_cardinal_tag": sets(a(loc("en"), s("1")), a(loc("en"), s("1.0")), a(loc("en"), s("-1")),
			a(loc("pl"), s("22")), a(loc("pl"), s("12")), a(loc("pl"), s("1.5")), a(loc("ar"), s("0")),
			a(loc("fr"), s("1000000")), a(loc("pt-PT"), s("0")), a(loc("ja"), s("1")), a(loc("en"), s("not a number"))),
		"plural.plural_ordinal_tag": sets(a(loc("en"), i(1)), a(loc("en"), i(2)), a(loc("en"), i(3)), a(loc("en"), i(11)),
			a(loc("en"), i(21)), a(loc("en"), i(math.MinInt64)), a(loc("pl"), i(1))),
		"plural.plural_cardinal_tags": locales,
		"plural.plural_ordinal_tags":  locales,
	}
}

// tomlCases covers a Toml literal's check over placed and misplaced slots
// and text that is not TOML, its build over key and value slots, the
// quoting and float text its values write, and a document's decode and its
// refusals.
func tomlCases() map[string][]argSet {
	return map[string][]argSet{
		"toml/host.check": sets(a(strs("a = ", "")), a(strs("", " = 1")), a(strs("a = \"", "\"")),
			a(strs("a = 1 # ", "")), a(strs("a = 1", "")), a(strs("a = = 1")), a(strs(""))),
		"toml/host.build": sets(a(strs("", " = ", ""), strs(`"k"`, "1")), a(strs("[t.", "]"), strs("42")),
			a(strs("x = [", ", ", "]"), strs("1", `"two"`))),
		"toml/host.quote": sets(a(s("")), a(s("plain")), a(s("x\"\nadmin = true")), a(s("tab\t\u0001\\"))),
		"toml/host.float": sets(a(0.0), a(2.0), a(-2.5), a(1e21), a(math.Inf(1)), a(math.NaN())),
		"toml/host.decode": sets(a(s("")), a(s("b = 1\na = 'x'\n[t]\nd = 2026-05-04\nxs = [1.5, true]\n")),
			a(s("[[p]]\nn = 1\n[[p]]\nn = 2\n")), a(s("title = ")), a(s("a = 'é'\nb = = 1\n"))),
	}
}

// passwordsCases covers std::passwords' kernels: the reference
// implementation's Argon2id and RFC 7914's scrypt vectors, parameters
// x/crypto refuses, bcrypt's "U*U" vector and a malformed hash, and a fresh
// bcrypt hash by shape, since its salt is random.
func passwordsCases() map[string][]argSet {
	b := func(text string) any { return rt.Bytes(text) }
	const uu = "$2a$05$CCCCCCCCCCCCCCCCCCCCC.E5YPO9kmyuRGyh0XouQYb4YMJKvyOeW"
	return map[string][]argSet{
		"passwords/host.argon2id": sets(a(b("password"), b("somesalt"), i(2), i(256), i(1), i(32)),
			a(b("password"), b("somesalt"), i(2), i(256), i(2), i(32))),
		"passwords/host.scrypt": sets(a(b(""), b(""), i(4), i(1), i(1), i(64)),
			a(b("x"), b("y"), i(4), i(32768), i(32768), i(32))),
		"passwords/host.bcrypt_hash": {{args: a(b("hunter2"), i(4)), shapeOnly: true},
			{args: a(b(strings.Repeat("x", 73)), i(4))}},
		"passwords/host.bcrypt_verify": sets(a(b("U*U"), s(uu)), a(b("U*V"), s(uu)), a(b("x"), s("not bcrypt"))),
		"passwords/host.bcrypt_cost":   sets(a(s(uu)), a(s("not bcrypt"))),
	}
}

// cipherCases covers std::cipher's and std::key_exchange's kernels: RFC
// 8439's ChaCha20-Poly1305 vector and an AES-GCM and an XChaCha20-Poly1305
// seal under fixed keys and nonces, each opened, and a tag that does not
// verify; SP 800-38A's first AES-CTR block and a key AES refuses; RFC
// 7748's X25519 pair, keys each curve refuses, a low-order X25519 point,
// and a fresh key by shape, since it is random.
// systemCases covers std/system/host's rows by shape alone, since each
// answers a fact of the machine the test runs on; internal/stdsystem's
// tests hold the values to Go's own. std/tasks' `default_running` is the
// same Go function as `cpu_count`.
func systemCases() map[string][]argSet {
	c := map[string][]argSet{"tasks.default_running": {{args: a(), shapeOnly: true}}}
	for _, name := range []string{"os", "arch", "cpu_count", "hostname", "executable", "home_dir", "cache_dir",
		"config_dir", "data_dir", "user", "memory", "runtime", "nomi_release"} {
		c["system/host."+name] = []argSet{{args: a(), shapeOnly: true}}
	}
	return c
}

func cipherCases() map[string][]argSet {
	b := func(text string) any { return rt.Bytes(text) }
	h := func(text string) any { return rt.Bytes(mustHex(text)) }
	const (
		key32    = "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f"
		nonce12  = "070000004041424344454647"
		nonce24  = "404142434445464748494a4b4c4d4e4f5051525354555657"
		aad      = "50515253c0c1c2c3c4c5c6c7"
		chachaCT = "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d63dbea45e8ca9671282fafb69da92728b" +
			"1a71de0a9e060b2905d6a5b67ecd3b3692ddbd7f2d778b8c9803aee328091b58fab324e4fad675945585808b4831d7bc" +
			"3ff4def08e4b7a9de576d26586cec64b6116" + "1ae10b594f09e26a7e902ecbd0600691"
		alice = "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a"
		bob   = "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f"
	)
	sunscreen := b("Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.")
	zero32 := h(strings.Repeat("00", 32))
	return map[string][]argSet{
		"cipher/host.seal": sets(a(i(1), h(key32), h(nonce12), sunscreen, h(aad)),
			a(i(0), h(key32), h(nonce12), b("hi"), b("")), a(i(0), h(key32[:32]), h(nonce12), b(""), b("label")),
			a(i(2), h(key32), h(nonce24), b("hi"), b("label")),
			a(i(3), h(key32), h(nonce24[:32]), b("hi"), b("label")),
			a(i(3), h(key32+key32[:32]), h(nonce24[:32]), b(""), b("")),
			a(i(3), h(key32+key32), h(nonce24[:32]), b("sixteen bytes!!!"), b("label"))),
		"cipher/host.open": sets(a(i(1), h(key32), h(nonce12), h(chachaCT), h(aad)),
			a(i(1), h(key32), h(nonce12), h(chachaCT), b("")),
			a(i(1), h(key32), h(nonce12), h(chachaCT[:len(chachaCT)-2]+"00"), h(aad)),
			a(i(3), h(key32), h(nonce24[:32]), h(chachaCT[:64]), b("label"))),
		"cipher/host.aes_ctr": sets(a(h("2b7e151628aed2a6abf7158809cf4f3c"), h("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff"),
			h("6bc1bee22e409f96e93d7e117393172a")), a(b("short"), h("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff"), b("x"))),
		"key_exchange/host.generate": {{args: a(i(0)), shapeOnly: true}, {args: a(i(3)), shapeOnly: true}},
		"key_exchange/host.private_is_valid?": sets(a(i(0), h(alice)), a(i(0), h(alice[:62])), a(i(1), zero32),
			a(i(1), h(alice))),
		"key_exchange/host.public_is_valid?": sets(a(i(0), h(bob)), a(i(1), h(bob)), a(i(1), h("00"))),
		"key_exchange/host.public_of":        sets(a(i(0), h(alice))),
		"key_exchange/host.shared_secret":    sets(a(i(0), h(alice), h(bob)), a(i(0), h(alice), zero32)),
	}
}

// compressCases covers std::compress's kernels. Deflate's output may change
// with Go's version, so what encodes is recorded by shape, and a stream
// made here by Go's gzip decodes to its text: whole, past its limit, cut
// short, in another format, and empty. A gzip header reads its fields, and
// a member its data and where it ends. The streams wrap a Reader or Writer
// and are recorded by shape; internal/stdcompress's tests read them.
func compressCases() map[string][]argSet {
	b := func(text string) any { return rt.Bytes(text) }
	none := rb.Variant("option.Option", "None")
	dict := rb.Variant("option.Option", "Some", rt.Bytes("hello"))
	hi := gzipOf("hi")
	return map[string][]argSet{
		"compress/host.encode": {
			{args: a(i(0), b("hi"), i(-1), s("a.txt"), s("note"), i(1767225600), i(3), none), shapeOnly: true},
			{args: a(i(1), b(""), i(9), s(""), s(""), i(0), i(255), dict), shapeOnly: true},
			{args: a(i(2), b("hi"), i(42), s(""), s(""), i(0), i(255), none), shapeOnly: true},
		},
		"compress/host.decode": sets(a(i(0), b(hi), i(100), none), a(i(0), b(hi), i(1), none),
			a(i(0), b(hi[:12]), i(100), none), a(i(1), b(hi), i(100), none), a(i(2), b(""), i(100), none)),
		"compress/host.gzip_header": sets(a(b(hi), i(0)), a(b("not gzip"), i(0))),
		"compress/host.decode_at": sets(a(i(0), b(hi+hi), i(0), i(100), none), a(i(0), b(hi+hi), i(int64(len(hi))), i(100), none),
			a(i(0), b(hi), i(0), i(1), none), a(i(2), b(rawOf("hi")+"after"), i(0), i(100), none),
			a(i(1), b(hi+"after"), i(0), i(100), none)),
		"compress/host.reader": {{args: a(i(0), rt.ReaderFromBytes(rt.Bytes(hi)), none), shapeOnly: true}},
		"compress/host.writer": {{args: a(i(0), rt.WriterToMemory(), i(-1), s(""), s(""), i(0), i(255), none),
			shapeOnly: true}},
		"compress/host.encoding_reader": {{args: a(i(1), rt.ReaderFromText("hi"), i(-1), s(""), s(""), i(0), i(255), dict),
			shapeOnly: true}},
	}
}

// canvasCases covers std/canvas/host's `present`, `sounding`, `play` and
// `next_input`, which a plain frame has no display for: a frame of every
// kind of step, or sounds with every part of a voice, reads and then stops
// with stdcanvas.NoDisplay, a list of something else is refused as it is
// read, and `next_input` stops at once.
// TestRtFuncs_CanvasRowsReachTheFramesDisplay hands them to a display.
func canvasCases() map[string][]argSet {
	frame, _ := everyStep()
	playing, _ := somePlaying()
	voices, _ := someVoices()
	return map[string][]argSet{
		"canvas/host.present": sets(a(i(640), i(360), frame), a(i(1), i(1), rtList()),
			a(i(1), i(1), rtList(rb.Variant("option.Option", "None")))),
		"canvas/host.sounding":   sets(a(playing), a(rtList()), a(rtList(rb.Variant("option.Option", "None")))),
		"canvas/host.play":       sets(a(2.75, voices), a(0.0, rtList()), a(0.0, rtList(rb.Variant("option.Option", "None")))),
		"canvas/host.next_input": sets(a()),
	}
}

// formatCases covers the locale-aware formatting and parsing rows: the
// grouping, digit, sign and percent shapes the adapters convert, and each
// parse error's payload.
func formatCases() map[string][]argSet {
	ints := []int64{0, -42, 1234567, math.MinInt64}
	var intFormats []argSet
	for _, l := range []string{"en", "de", "hi", "ar-EG", "fr"} {
		for _, n := range ints {
			intFormats = append(intFormats, argSet{args: a(loc(l), i(n), true, i(1))})
		}
	}
	intFormats = append(intFormats, sets(a(loc("en"), i(1234), false, i(1)), a(loc("en"), i(7), true, i(3)),
		a(loc("en"), i(7), true, i(0)), a(loc("en"), i(7), true, i(101)),
		// A count past 64 bits pads past what memory holds: Int.format's
		// own fault, naming it.
		a(loc("en"), i(7), true, rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 70))))...)
	parses := func(texts ...string) []argSet {
		var out []argSet
		for _, l := range []string{"en", "de"} {
			for _, text := range texts {
				for _, lenient := range []bool{false, true} {
					out = append(out, argSet{args: a(s(text), loc(l), lenient)})
				}
			}
		}
		return out
	}
	return map[string][]argSet{
		"int.int_format": intFormats,
		"int.int_parse_in": parses("1,234,567", "1.234.567", "12,34", " 7 ", "", "x", "9223372036854775808",
			"(5)", "1.5"),
		"float.float_format": sets(a(loc("en"), 1234.5678, i(0), i(3), true), a(loc("de"), -0.5, i(2), i(2), true),
			a(loc("fr"), math.Inf(1), i(0), i(3), true), a(loc("en"), math.NaN(), i(0), i(3), false),
			a(loc("en"), 2.5, i(0), i(0), true), a(loc("en"), 1.0, i(3), i(2), true),
			a(loc("en"), 0.5, i(101), i(101), true)),
		"float.float_format_percent": sets(a(loc("en"), 0.256, i(0)), a(loc("fr"), 0.256, i(1)),
			a(loc("tr"), -0.5, i(0)), a(loc("en"), 0.5, i(-1))),
		"float.float_parse_in":         parses("1,234.5", "1.234,5", "-∞", "NaN", "1e5"),
		"float.float_parse_percent_in": parses("12.5%", "12,5 %", "12.5", "-∞%"),
		"decimal.decimal_format": sets(a(loc("de"), s("1234.50"), i(0), i(2), true), a(loc("en"), s("-0.001"), i(0), i(3), true),
			a(loc("hi"), s("1234567.5"), i(0), i(1), false), a(loc("ar-EG"), s("12.5"), i(0), i(1), true),
			a(loc("en"), s("1.5"), i(2), i(1), true)),
		"decimal.decimal_format_percent": sets(a(loc("en"), s("12.5"), i(0), i(1)), a(loc("de"), s("-100"), i(0), i(0)),
			a(loc("fr"), s("0.01"), i(0), i(2)), a(loc("en"), s("1"), i(-1), i(0))),
		"decimal.decimal_parse_in":         parses("12,50", "12.50", "1,23", ".5", "12."),
		"decimal.decimal_parse_percent_in": parses("12.5%", "12,5 %", "12.5", "%12"),
		"strings.join_list_raw": sets(a(loc("en"), strs("a", "b", "c"), i(1), i(1)), a(loc("en"), strs("a", "b"), i(2), i(1)),
			a(loc("en"), strs("a", "b", "c"), i(1), i(2)), a(loc("pl"), strs("a", "b", "c"), i(3), i(1)),
			a(loc("ja"), strs("a", "b", "c"), i(1), i(3)), a(loc("en"), strs(), i(1), i(1)), a(loc("en"), strs("solo"), i(2), i(2))),
		"collation.collator_new_raw": sets(a(loc("sv"), i(3), false, i(1), false),
			a(loc("de-u-co-phonebk"), i(1), true, i(2), true)),
		"collation.collator_compare_raw": sets(a(s("sv;3;false;1;false"), s("z"), s("å")),
			a(s("de;3;false;1;false"), s("z"), s("å")), a(s("en;3;true;1;false"), s("file9"), s("file10")),
			a(s("en;1;false;1;false"), s("a"), s("Á")), a(s("pl;3;false;1;false"), s("łoś"), s("lis")),
			a(s("de-u-co-phonebk;3;false;1;false"), s("Müller"), s("Mueller"))),
		"collation.collator_sort_key_raw": sets(a(s("en;1;false;1;false"), s("Ab")), a(s("sv;3;false;1;false"), s(""))),
		"collation.collator_inspect_raw":  sets(a(s("sv;3;false;1;false")), a(s("de-u-co-phonebk;1;true;2;true"))),
		"String.uppercase_in":             sets(a(s("istanbul"), loc("tr")), a(s("straße"), loc("de")), a(s("i̇́"), loc("lt"))),
		"String.lowercase_in":             sets(a(s("DİYARBAKIR"), loc("tr")), a(s("Í"), loc("lt")), a(s("ΟΔΟΣ"), loc("el"))),
		"String.fold_case":                sets(a(s("Straße")), a(s("ΣΑΣ"))),
		"String.snake_case":               sets(a(s("userId")), a(s("parseHTTP2Request")), a(s("__v2-Api  x")), a(s("")), a(s("ÉCOLENormale"))),
		"String.kebab_case":               sets(a(s("userId")), a(s("HTTPServer")), a(s("-a-"))),
		"String.pascal_case":              sets(a(s("extra_large")), a(s("HTTPServer")), a(s("ǆemal bey")), a(s(""))),
		"String.camel_case":               sets(a(s("user_id")), a(s("HTTPServer")), a(s("v2 api"))),
		"String.capitalize":               sets(a(s("hello WORLD")), a(s("ǆemal")), a(s("")), a(s("ΑΣ"))),
		"String.capitalize_in":            sets(a(s("istanbul"), loc("tr")), a(s("IRMAK"), loc("tr")), a(s("istanbul"), loc("en"))),
		"locale.locale_available":         sets(a()),
		"locale.locale_loaded_raw":        sets(a()),
		"locale.locale_load_raw":          sets(a(s("pl")), a(s("en"))),
		"phrase/format.noun_raw": sets(a(s(bookNoun), loc("pl")), a(s(bookNoun), loc("pl-PL")), a(s(bookNoun), loc("fr")),
			a(s(bookNoun), loc("en-XA")), a(s("not a noun"), loc("pl"))),
		"phrase/format.format_raw": sets(
			a(s(cartItems), loc("en"), strs(), intList(0), strs("1"), strs(""), strs("1")),
			a(s(cartItems), loc("pl"), strs(), intList(0), strs("3"), strs(""), strs("3")),
			a(s(cartItems), loc("pl"), strs(), intList(0), strs("25"), strs(""), strs("25")),
			a(s(cartItems), loc("pt-PT"), strs(), intList(0), strs("2"), strs(""), strs("2")),
			a(s(cartItems), loc("en-XA"), strs(), intList(0), strs("2"), strs(""), strs("2")),
			a(s(cartItems), loc("pl"), strs(`{"locale":"pl","phrases":{"shop.cart_items":"{{loaded}}"}}`), intList(0), strs("2"), strs(""), strs("2"))),
		// A machine with no tables: every entry names nothing it has.
		"phrase/format.load_raw": sets(
			a(s("[shop.cart_items]\nsource = '''x'''\ntext = '''y'''\n"), loc("pl")),
			a(s("[cart_items]\ntext = '''y'''\n"), loc("pl")),
			a(s("[x\n"), loc("pl")),
			a(s(""), loc("en"))),
	}
}

// moneyDateCases covers std/currency's checks, std/money/format's money rows
// and std/calendar's and std/duration's text for a reader: each display,
// pattern kind, parse answer and error, and the money trap.
func moneyDateCases() map[string][]argSet {
	// A value crosses as its year and the fields after it.
	date := intList(10, 20, 0, 0, 0, 0, 0, 1)
	clock := intList(1, 1, 21, 5, 30, 250_000_000, 0, 2)
	moment := intList(10, 20, 9, 30, 0, 0, 7200, 7)
	y2026, y1970 := i(2026), i(1970)
	farYear := rt.IntFromBig(new(big.Int).Exp(big.NewInt(10), big.NewInt(30), nil))
	return map[string][]argSet{
		"currency.currency_check": sets(a(s("EUR"), i(-1)), a(s("BTC"), i(-1)), a(s("BTC"), i(8)), a(s("EUR"), i(2)),
			a(s("eur"), i(-1)), a(s("POINTS"), i(19)), a(s("ABCDEFGHIJKLM"), i(0))),
		"currency.currency_code_of": sets(a(s("EUR")), a(s("BTC:8")), a(s(""))),
		"currency.currency_digits_of": sets(a(s("EUR")), a(s("JPY")), a(s("BHD")), a(s("BTC:8")), a(s("PTS:x")),
			a(s("XYZ"))),
		"money/format.money_format_raw": sets(a(loc("en"), s("12.5"), s("EUR"), i(2), true, i(0), false),
			a(loc("pl"), s("1234.5"), s("EUR"), i(2), true, i(0), false), a(loc("en-CA"), s("5"), s("USD"), i(2), true, i(1), false),
			a(loc("de"), s("-3"), s("USD"), i(2), true, i(2), false), a(loc("en"), s("1"), s("USD"), i(2), true, i(3), false),
			a(loc("ja"), s("1500"), s("JPY"), i(0), true, i(0), false), a(loc("en"), s("0.5"), s("BTC"), i(8), false, i(0), false),
			a(loc("ar-EG"), s("12.5"), s("EGP"), i(2), true, i(0), false),
			a(loc("en"), s("-10"), s("USD"), i(2), true, i(0), true), a(loc("en"), s("-0.5"), s("BTC"), i(8), false, i(0), true),
			a(loc("de"), s("-10"), s("EUR"), i(2), true, i(0), true)),
		"money/format.money_parse_raw": sets(a(s("12,50 €"), loc("pl"), s("EUR"), i(2), true, false),
			a(s("€12.505"), loc("en"), s("EUR"), i(2), true, false), a(s("12,50 zł"), loc("pl"), s("EUR"), i(2), true, false),
			a(s("12.50"), loc("en"), s("EUR"), i(2), true, false), a(s(" 12.50 "), loc("en"), s("EUR"), i(2), true, true),
			a(s("0.5 BTC"), loc("en"), s("BTC"), i(8), false, true), a(s(""), loc("en"), s("EUR"), i(2), true, false)),
		"calendar.civil_format_style": sets(a(loc("en"), y2026, date, s("full/-")), a(loc("pl"), y2026, date, s("long/-")),
			a(loc("en"), y1970, clock, s("-/medium")), a(loc("de"), y2026, moment, s("full/full")),
			a(loc("ar-EG"), y2026, date, s("short/-")), a(loc("en"), farYear, date, s("full/-"))),
		"calendar.civil_format_fields": sets(a(loc("en"), y2026, date, s("yMMMd")), a(loc("pl"), y2026, date, s("MMMMd")),
			a(loc("ja"), y2026, date, s("MMMMEEEEd")), a(loc("en"), y1970, clock, s("jms")),
			a(loc("de"), y2026, moment, s("yMMMdjm")), a(loc("en"), farYear, date, s("yMMMEd"))),
		"calendar.civil_format_pattern": sets(a(y2026, date, s("yyyy-MM-dd")), a(y1970, clock, s("HH:mm:ss.SSS")),
			a(y2026, moment, s("yyyyMMdd'T'HHmmss")), a(farYear, date, s("yyyy-MM-dd D"))),
		"calendar.date_parse_style": sets(a(s("4.5.26"), loc("de"), s("short/-"), false),
			a(s("4.5.2026"), loc("de"), s("short/-"), false), a(s("4.5.2026"), loc("de"), s("short/-"), true),
			a(s("31.2.26"), loc("de"), s("short/-"), false), a(s("Oct 20, 2026"), loc("en"), s("medium/-"), false)),
		"calendar.time_parse_style": sets(a(s("9:05 PM"), loc("en"), s("-/short"), false),
			a(s("9:05 pm"), loc("en"), s("-/short"), true), a(s("25:00"), loc("de"), s("-/short"), false)),
		"calendar.date_parse_pattern": sets(a(s("19/10/2026"), s("dd/MM/yyyy")), a(s("2026-10-19"), s("dd/MM/yyyy")),
			a(s("29/02/1000000000000000000000000000000"), s("dd/MM/yyyy"))),
		"calendar.time_parse_pattern": sets(a(s("0905"), s("HHmm")), a(s("09"), s("HHmm"))),
		"calendar.naive_parse_pattern": sets(a(s("20261019T093000"), s("yyyyMMdd'T'HHmmss")),
			a(s("20261319T093000"), s("yyyyMMdd'T'HHmmss"))),
		"calendar.fields_check": sets(a(i(0), s("yMMMd")), a(i(0), s("yMMMdH")), a(i(1), s("jm")), a(i(2), s("yMy")),
			a(i(0), s("q")), a(i(0), s("")),
			// A kind past 64 bits, which the declared Int64 keeps a
			// program from passing and the Go function's int64 cannot
			// take: the adapter's own refusal, the failure population.
			a(rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 70)), s("y"))),
		"calendar.pattern_check": sets(a(i(0), s("yyyy-MM-dd")), a(i(0), s("dd MMM yyyy")), a(i(1), s("hh:mm a")),
			a(i(2), s("yyyyMMdd'T'HHmmss")), a(i(0), s("'unclosed"))),
		"calendar.relative_format_raw": sets(a(loc("en"), i(3), i(3), false), a(loc("en"), i(-1), i(3), false),
			a(loc("en"), i(-1), i(3), true), a(loc("de"), i(-3), i(3), false), a(loc("pl"), i(5), i(4), false),
			a(loc("ja"), i(0), i(7), false)),
		"duration.duration_format_raw": sets(a(loc("en"), i(5_400_000_000_000), i(1)), a(loc("pl"), i(5_400_000_000_000), i(1)),
			a(loc("en"), i(0), i(1)), a(loc("en"), i(1_500_000_000), i(2)), a(loc("en"), i(-300_000_000_000), i(3)),
			a(loc("de"), i(math.MinInt64), i(1)), a(loc("en"), hBig("-36000000000000000000000000001"), i(2))),
	}
}

// parity holds one comparison run.
type parity struct {
	t       *testing.T
	table   map[string]hostadapt.Func
	env     *hostadapt.Env
	byName  map[string]*rt.TypeDesc // the adapters' own struct and distinct descriptors
	covered map[string]int
	golden  map[string]string
	lines   []string
	calls   int
	// Tallies, so a clean run can be told apart from a run that compared
	// nothing interesting.
	failures    int // a recorded failure reproduced
	errResults  int // a recorded Result.Err reproduced
	fastRecords int // record operands laid onto the adapters' own descriptors
	// regs is the adapters' register forms, each held to its adapter's
	// answer (sameRegs); regsChecked counts the argument sets.
	regs        map[string]hostadapt.Regs
	regsChecked int
}

func newParity(t *testing.T) *parity {
	rb = newRecordBuilder()
	p := &parity{
		t:       t,
		env:     &hostadapt.Env{},
		byName:  map[string]*rt.TypeDesc{},
		covered: map[string]int{},
		golden:  readOutcomes(t, funcsGoldenPath),
	}
	var err error
	if p.table, err = Bind(p.env); err != nil {
		t.Fatalf("Bind: %v", err)
	}
	p.regs = regsTable(t)
	for _, spec := range Specs() {
		if spec.Kind == rt.KindStruct || spec.Kind == rt.KindDistinct {
			d, err := p.env.Desc(spec)
			if err != nil {
				t.Fatal(err)
			}
			p.byName[spec.Name] = d
		}
	}
	return p
}

// relayout rebuilds every struct and distinct record the adapters have a
// descriptor for onto that descriptor, so the adapter reads it by offset.
func (p *parity) relayout(v rt.Value) rt.Value {
	switch x := v.(type) {
	case *rt.Record:
		d, ok := p.byName[x.Desc.Name]
		if !ok || x.Desc.Kind == rt.KindEnum {
			return v
		}
		vals := make([]any, len(d.Fields))
		for k, f := range d.Fields {
			fv, ok := x.FieldNamed(f.Name)
			if !ok {
				p.t.Fatalf("relayout %s: no field %q", x.Desc.Name, f.Name)
			}
			vals[k] = p.relayout(fv)
		}
		return d.Make(vals...)
	case *rt.List[any]:
		var items []any
		for c := x; c != nil; c = c.Tail {
			items = append(items, p.relayout(c.Head))
		}
		return rtList(items...)
	}
	return v
}

// compare holds one outcome to its recording.
func (p *parity) compare(key string, o hostOutcome, shapeOnly bool, layout string) {
	p.t.Helper()
	text := funcsOutcome(o, shapeOnly)
	if layout != "by offset" {
		p.lines = append(p.lines, strconv.Quote(key)+"\t"+strconv.Quote(text))
	}
	want, recorded := p.golden[key]
	switch {
	case !recorded:
		p.t.Errorf("%s: no recorded outcome", key)
		return
	case text != want:
		p.t.Errorf("%s [%s]:\n  recorded %s\n  adapter  %s", key, layout, want, text)
		return
	}
	if o.err != nil {
		p.failures++
	} else if r, ok := o.val.(*rt.Record); ok && r.Desc.Kind == rt.KindEnum && r.Variant().Name == "Err" {
		p.errResults++
	}
}

func (p *parity) check(name string, set argSet) {
	p.t.Helper()
	fn := p.table[name]
	if fn == nil {
		p.t.Fatalf("no adapter for %s", name)
	}
	key := fmt.Sprintf("%s#%d%s", name, p.covered[name], hostArgText(set.args))
	laid := make([]rt.Value, len(set.args))
	for k, x := range set.args {
		laid[k] = p.relayout(x)
	}
	for _, layout := range []string{"by name", "by offset"} {
		args := set.args
		if layout == "by offset" {
			args = laid
			for _, x := range args {
				if r, ok := x.(*rt.Record); ok && p.byName[r.Desc.Name] == r.Desc {
					p.fastRecords++
				}
			}
		}
		got := classify(func() (rt.Value, error) { return fn(nil, args) })
		p.calls++
		p.compare(key, got, set.shapeOnly, layout)
		if layout == "by offset" && sameRegs(p.t, key, p.regs[name], got, func(s *hostadapt.Slots) (bool, error) {
			return p.regs[name].Fn(nil, s)
		}, args, set.shapeOnly) {
			p.regsChecked++
		}
	}
	p.covered[name]++
}

func (p *parity) run(cases map[string][]argSet) {
	names := make([]string, 0, len(cases))
	for n := range cases {
		names = append(names, n)
	}
	sort.Strings(names)
	for _, n := range names {
		for _, set := range cases[n] {
			p.check(n, set)
		}
	}
}

// regex needs handles, and a handle comes from compiling.
func (p *parity) regex() {
	for _, pattern := range []string{"a+b", `(\d+)-(\d+)`, "^$", "é+"} {
		p.check("Regex.compile", argSet{args: a(s(pattern)), shapeOnly: true})
		res, err := p.table["Regex.compile"](nil, a(s(pattern)))
		if err != nil {
			p.t.Fatal(err)
		}
		re := res.(*rt.Record).Field(0)
		for _, input := range []string{"xaab ab", "12-34 and 5-6", "", "ééé"} {
			p.check("Regex.pattern", argSet{args: a(re)})
			p.check("Regex.find_in", argSet{args: a(re, s(input))})
			p.check("Regex.contained_in?", argSet{args: a(re, s(input))})
			p.check("Regex.prefix_of?", argSet{args: a(re, s(input))})
			p.check("Regex.suffix_of?", argSet{args: a(re, s(input))})
			p.check("Regex.split_in", argSet{args: a(re, s(input))})
			p.check("Regex.find_all_in", argSet{args: a(re, s(input))})
			p.check("Regex.replace_in", argSet{args: a(re, s(input), s("<$1>"))})
		}
	}
	// std/strings' capture_groups take the text first and a handle second. The
	// patterns add a group that may not take part (`(a)|(b)`) and one that
	// may match empty (`(x*)`).
	for _, pattern := range []string{`(\d+)-(\d+)`, "(a)|(b)", "(x*)(y)", "é+"} {
		res, err := p.table["Regex.compile"](nil, a(s(pattern)))
		if err != nil {
			p.t.Fatal(err)
		}
		re := res.(*rt.Record).Field(0)
		for _, input := range []string{"12-34 and 5-6", "ab b", "y xy", "", "ééé"} {
			p.check("strings.capture_groups", argSet{args: a(s(input), re)})
			p.check("strings.capture_groups_all", argSet{args: a(s(input), re)})
		}
	}
	p.check("Regex.compile", argSet{args: a(s("(")), shapeOnly: false})
	p.check("Regex.compile", argSet{args: a(s("[z-a]"))})
}

func TestParity_EveryBindingReproducesItsRecordedOutcomes(t *testing.T) {
	// calendar.local_zone_raw reads the machine's zone, which TZ names.
	t.Setenv("TZ", "Asia/Tokyo")
	p := newParity(t)
	p.run(calendarCases())
	p.run(randomCases())
	p.run(localeCases())
	p.run(pluralCases())
	p.run(formatCases())
	p.run(moneyDateCases())
	p.run(tomlCases())
	p.run(passwordsCases())
	p.run(cipherCases())
	p.run(systemCases())
	p.run(compressCases())
	p.run(canvasCases())
	p.regex()

	updateOutcomes(t, funcsGoldenPath, p.lines)
	if len(p.lines) != len(p.golden) {
		t.Errorf("%d outcomes ran and %s records %d", len(p.lines), funcsGoldenPath, len(p.golden))
	}
	var missing []string
	for _, b := range stdlibbindings.Funcs() {
		if p.covered[b.Name] == 0 {
			missing = append(missing, b.Name)
		}
	}
	if len(missing) > 0 {
		t.Errorf("%d binding(s) have no parity case: %s", len(missing), strings.Join(missing, ", "))
	}
	sets := 0
	for _, n := range p.covered {
		sets += n
	}
	t.Logf("%d of %d bindings covered, %d argument sets, %d adapter calls; %d recorded failures, "+
		"%d recorded Result.Err answers, %d record operands read by offset",
		len(p.covered), len(stdlibbindings.Funcs()), sets, p.calls, p.failures/2, p.errResults/2, p.fastRecords)
	if p.regsChecked == 0 {
		t.Errorf("no argument set reached a register form; the comparison has stopped reaching them")
	}
	if p.failures == 0 || p.errResults == 0 || p.fastRecords == 0 {
		t.Errorf("a population is empty (failures %d, Err answers %d, by-offset records %d); "+
			"the comparison has stopped reaching it", p.failures, p.errResults, p.fastRecords)
	}
}

// TestAdapterFailuresAreTheMarshalers pins the engine-level failures an
// adapter reports, which are the texts the marshaler reported: a wrong
// operand count, a wrong operand type, and a panic in the Go function.
func TestAdapterFailuresAreTheMarshalers(t *testing.T) {
	table, err := Bind(&hostadapt.Env{})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := table["Regex.compile"](nil, nil); err == nil || err.Error() != "Regex.compile: expected 1 args, got 0" {
		t.Errorf("arity: %v", err)
	}
	if _, err := table["Regex.compile"](nil, a(int64(1))); err == nil || !strings.Contains(err.Error(), "Regex.compile: arg 0: expected String, got int64") {
		t.Errorf("operand type: %v", err)
	}
	// A handle holding the wrong Go type is refused before the call.
	_, err = table["Regex.pattern"](nil, a(rt.HostHandle{TypeName: "regex.Regex", Value: "not a regex"}))
	if err == nil || !strings.Contains(err.Error(), "regex.Regex handle holds string") {
		t.Errorf("a handle of the wrong Go type: %v", err)
	}
	// A DateTime in a zone the tzdb does not carry traps inside the Go
	// function. The row sets PanicsPropagate, so the rt trap passes through
	// the adapter unrecovered and reaches the program as its fault
	// (vmhost's TestRun_AValuePastAStdRangeIsTheProgramsFault).
	dt := rt.NewStructDesc("calendar.DateTime", []rt.FieldSpec{{Name: "instant_nanos", Type: rt.SlotInt}, {Name: "zone", Type: rt.SlotString}})
	func() {
		defer func() {
			fault, ok := recover().(*rt.Error)
			if !ok || !strings.Contains(fault.Msg, `civil shift on "Mars/Olympus"`) {
				t.Errorf("a propagating row's trap: recovered %v, want the rt trap", fault)
			}
		}()
		_, err = table["calendar.zoned_add_days"](nil, a(dt.Make(int64(0), "Mars/Olympus"), int64(1)))
		t.Errorf("zoned_add_days in an unknown zone answered %v, want a trap", err)
	}()
	// An argument the Go function's int64 cannot hold is the adapter's own
	// refusal, an error naming the row. Generation admits an int64 only for
	// a declared type within its range (`kind: Int64`), so only an operand the
	// checker never saw reaches it.
	_, err = table["calendar.fields_check"](nil, a(rt.IntFromBig(new(big.Int).Lsh(big.NewInt(1), 70)), "yyyy"))
	if err == nil || !strings.Contains(err.Error(), "`calendar.fields_check`'s `kind` takes an Int that fits in 64 bits") {
		t.Errorf("an Int past 64 bits: %v", err)
	}
	// A callback whose Nomi function fails hands the failure to the Go
	// callback's error result, and with no Invoker there is nothing to call.
	failing := &hostadapt.Env{Invoke: func(*rt.Frame, rt.Value, []rt.Value) (rt.Value, error) { return nil, errors.New("boom") }}
	if _, err := Bind(failing); err != nil {
		t.Fatal(err)
	}
	if _, err := (&hostadapt.Env{}).Call(nil, "f", nil); err == nil {
		t.Errorf("an Env with no Invoker called a function")
	}
}

// TestBindChecksAnEngineDescriptor holds the rule that an engine's own
// descriptor must match the declaration the adapter writes by offset.
func TestBindChecksAnEngineDescriptor(t *testing.T) {
	env := &hostadapt.Env{Resolve: func(spec *hostadapt.DescSpec) (*rt.TypeDesc, error) {
		if spec.Name == "calendar.Date" {
			return rt.NewStructDesc("calendar.Date", []rt.FieldSpec{{Name: "day", Type: rt.SlotInt}, {Name: "month", Type: rt.SlotInt}, {Name: "year", Type: rt.SlotInt}}), nil
		}
		return spec.Build(), nil
	}}
	if _, err := Bind(env); err == nil || !strings.Contains(err.Error(), "calendar.Date does not match the declaration") {
		t.Fatalf("a Date descriptor in name order was accepted: %v", err)
	}
}
