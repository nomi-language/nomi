package stdlibadapters

import (
	"math"
	"strings"

	"github.com/nomi-language/nomi/rt"
)

// hostMade is an argument no text can hold, written as the call that makes
// it: a letter c, a host function's name and its arguments. value is what the
// call answers, out of its Ok.
type hostMade struct {
	name  string
	args  []any
	value any
}

// hostObservers is, for each type whose values are handles, the function
// whose answer a case compares in the value's place.
var hostObservers = map[string]string{
	"regex.Regex":     "Regex.pattern",
	"bytes.Builder":   "bytes.Builder.to_bytes",
	"hash.Hasher":     "hash.Hasher.finish",
	"dynamic.Dynamic": "dynamic.Dynamic.inspect",
	// Of the handles of http/host, a message read whole.
	"http/host.Handle": "http/host.wire_body",
}

// handleType is the type of a value that is a handle, or "".
func handleType(v any) string {
	switch v := v.(type) {
	case rt.HostHandle:
		return v.TypeName
	case rt.BytesBuilder:
		return "bytes.Builder"
	case rt.Hasher:
		return "hash.Hasher"
	case rt.Dynamic:
		return "dynamic.Dynamic"
	case rt.HTTPHandle:
		return "http/host.Handle"
	}
	return ""
}

// made calls a host function for a value to be an argument.
func (x *hostExport) made(name string, args ...any) hostMade {
	v := x.told(name, hostValues(args)...)
	if r, ok := v.(*rt.Record); ok && r.Desc.Short == "Result" {
		if r.Variant().Name != "Ok" {
			x.t.Fatalf("%s(%v) is no value", name, args)
		}
		v = r.Field(0)
	}
	return hostMade{name, args, v}
}

// hostValues is args as the functions take them.
func hostValues(args []any) []any {
	out := make([]any, len(args))
	for i, a := range args {
		if m, ok := a.(hostMade); ok {
			a = m.value
		}
		out[i] = a
	}
	return out
}

// handleCases is the argument lists of the functions that take or answer a
// handle. nomi-regex is held to Go by TestRegexExport's cases, so those of
// Regex here are a few for each function.
func (x *hostExport) handleCases() map[string][][]any {
	cases := map[string][][]any{}
	call := func(name string, args ...any) { cases[name] = append(cases[name], args) }

	patterns := []string{"", "a+", "(a)(b)?", `(?P<year>\d+)-(?P<month>\d+)`, `\Qab`, "é|x", "^a|b$", "(?i)straße"}
	texts := []string{"", "a", "aaba", "2024-05 and 1999-12", "ab", "xéx", "STRASSE", "b\nb"}
	for _, p := range append([]string{"(", "a**", "[z-a]", `\p{Foo}`, "(?P<a>x)(?P<a>y)"}, patterns...) {
		call("Regex.compile", p)
	}
	for _, p := range patterns {
		re := x.made("Regex.compile", p)
		call("Regex.pattern", re)
		for _, s := range texts {
			for _, name := range []string{"contained_in?", "prefix_of?", "find_in", "find_all_in", "split_in"} {
				call("Regex."+name, re, s)
			}
			// Go panics for the pattern that leaves a \Q open, with a text of
			// its own the second time (rust/go-defects.md).
			if p != `\Qab` {
				call("Regex.suffix_of?", re, s)
			}
			call("Regex.replace_in", re, s, "<$1${year}$$>")
			call("strings.capture_groups", s, re)
			call("strings.capture_groups_all", s, re)
		}
	}

	ints := []any{int64(0), int64(1), int64(-1), int64(127), int64(128), int64(-129), int64(1<<40 + 3), int64(math.MaxInt64), int64(math.MinInt64),
		hBig("18446744073709551615"), hBig("18446744073709551616"), hBig("-18446744073709551617"), hBig("123456789012345678901234567890123")}
	floats := []any{0.0, math.Copysign(0, -1), 1.5, 0.1, 1e300, math.Inf(1), math.NaN(), 5e-324}
	for _, n := range append([]any{int64(16)}, ints[:8]...) {
		call("bytes.builder_new", n)
	}
	b := x.made("bytes.builder_new", int64(4))
	both := func(name string, args []any) {
		for _, a := range args {
			call("bytes.Builder."+name, b, a)
			// The value before is appended to again and again, which copies it.
			next := x.made("bytes.Builder.push", b, rt.Byte(7))
			call("bytes.Builder."+name, next, a)
		}
	}
	both("push", []any{rt.Byte(0), rt.Byte(255)})
	both("push_bytes", []any{rt.Bytes(""), rt.Bytes("ab\xff")})
	both("push_string", []any{"", "é"})
	for _, name := range []string{"int8", "int16_be", "int16_le", "int32_be", "int32_le", "int64_be", "int64_le", "uvarint", "varint"} {
		both("push_"+name, ints)
	}
	for _, name := range []string{"float32_be", "float32_le", "float64_be", "float64_le"} {
		both("push_"+name, floats)
	}
	call("bytes.Builder.length", b)
	call("bytes.Builder.to_bytes", b)
	long := b
	for range 5 {
		long = x.made("bytes.Builder.push_string", long, "0123456789")
		call("bytes.Builder.length", long)
		call("bytes.Builder.to_bytes", long)
	}

	for code := range int64(13) {
		call("hash.hasher_new", code)
		call("hash.hasher_new_hmac", code, hBytes("key"))
		for _, h := range []hostMade{x.made("hash.hasher_new", code), x.made("hash.hasher_new_hmac", code, x.longBlob())} {
			for range 20 {
				h = x.made("hash.Hasher.update", h, x.longBlob())
				call("hash.Hasher.finish", h)
				call("hash.Hasher.update", h, x.longBlob())
				if x.rnd.Intn(4) == 0 {
					break
				}
			}
		}
	}

	object := func(entries ...any) any {
		var text strings.Builder
		for i := 0; i < len(entries); i += 2 {
			if i > 0 {
				text.WriteString(",")
			}
			text.WriteString(hostQuoted(entries[i].(string)) + ":" + entries[i+1].(string))
		}
		return x.decoded("{" + text.String() + "}")
	}
	jsons := []any{
		x.decoded("null"), x.decoded("true"), x.decoded("1"), x.decoded("-9223372036854775808"), x.decoded("9223372036854775808"), x.decoded("1.0"), x.decoded("2.5"), x.decoded("1e300"),
		x.decoded("1e21"), x.decoded("-0.0"), x.decoded("0.00001"), x.decoded(`"a\u0000\"é"`), x.decoded("[]"), x.decoded("[1,[2,null],\"x\"]"), x.decoded("{}"),
		object("b", "1", "a", "{\"x\":[1.5]}", "é\n", "null", "", "2"), hVariant("json.Json", "Float", math.NaN()), hVariant("json.Json", "Float", math.Inf(-1)),
	}
	for range 60 {
		jsons = append(jsons, x.json(4))
	}
	for _, j := range jsons {
		call("json.Json.to_dynamic", j)
		d := x.made("json.Json.to_dynamic", j)
		for _, name := range []string{"as_string", "as_int", "as_float", "as_bool", "as_list", "as_dict", "null?", "inspect"} {
			call("dynamic.Dynamic."+name, d)
		}
		for _, key := range []string{"", "a", "b", "é\n", "x"} {
			call("dynamic.Dynamic.field", d, key)
			call("dynamic.Dynamic.has?", d, key)
		}
		for _, path := range []string{"", "a", "a.x", "a.x.y", "a..x", ".", "b.c", "\"."} {
			call("dynamic.Dynamic.path", d, path)
		}
		for _, at := range []any{int64(0), int64(1), int64(-1), int64(7), int64(math.MaxInt64), hBig("-123456789012345678901")} {
			call("dynamic.Dynamic.index", d, at)
		}
	}
	return cases
}

// decoded is a Json, from its text.
func (x *hostExport) decoded(text string) any { return x.made("json.Json.decode", text).value }

func hostQuoted(s string) string { return strings.ReplaceAll(`"`+s+`"`, "\n", `\n`) }
