package stdlibadapters

import (
	"bufio"
	"bytes"
	"context"
	"crypto"
	cryptorand "crypto/rand"
	"crypto/rsa"
	"crypto/sha256"
	"crypto/x509"
	"encoding/asn1"
	"encoding/hex"
	"encoding/json"
	"encoding/pem"
	"fmt"
	"io"
	"maps"
	"math/big"
	"math/rand"
	"os"
	"reflect"
	"slices"
	"strconv"
	"strings"
	"testing"
	"testing/cryptotest"

	"github.com/nomi-language/nomi/internal/stdcipher"
	"github.com/nomi-language/nomi/internal/stdcompress"
	"github.com/nomi-language/nomi/internal/stdhttp"
	"github.com/nomi-language/nomi/internal/stdlibbindings"
	"github.com/nomi-language/nomi/internal/stdpasswords"
	"github.com/nomi-language/nomi/rt"
)

// A cryptoCase is one call of a function of std's cryptography and
// compression, as a line of JSON. Bytes and text are in hexadecimal, numbers
// in decimal, and an absent value is "none". The first element of Want says
// how the call went: "ok" before what it answered, "err" before the reason of
// a function's own Err, or "trap" before the text it aborted with.
//
//	{"name":"passwords/host.bcrypt_cost","args":["243261"],"want":["ok","none"]}
type cryptoCase struct {
	Name string   `json:"name"`
	Args []string `json:"args"`
	Want []string `json:"want"`
}

// TestCryptoExport writes what the functions of cryptoFuncs answer, for the
// Rust engine's to answer the same (rust/nomi-crypto/tests/cases.rs). It runs
// only when NOMI_CRYPTO_EXPORT names the file to write, an absolute path. The
// cases come from fixed seeds, crypto/rand's among them, so two runs write one
// file.
func TestCryptoExport(t *testing.T) {
	path := os.Getenv("NOMI_CRYPTO_EXPORT")
	if path == "" {
		t.Skip("writes the cryptography and compression functions' answers for the Rust engine; set NOMI_CRYPTO_EXPORT to the file to write")
	}
	file, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	out := bufio.NewWriter(file)
	x := writeCryptoCases(t, out)
	if err := out.Flush(); err != nil {
		t.Fatal(err)
	}
	total := 0
	for _, name := range slices.Sorted(maps.Keys(x.funcs)) {
		if x.counts[name] == 0 {
			t.Errorf("no case of %s", name)
		}
		t.Logf("%s: %d cases", name, x.counts[name])
		total += x.counts[name]
	}
	t.Logf("%d cases of %d functions: %v", total, len(x.counts), x.went)
}

// writeCryptoCases writes every case to out, and answers how many there are.
func writeCryptoCases(t *testing.T, out io.Writer) *cryptoExport {
	cryptotest.SetGlobalRandom(t, 20261227)
	x := &cryptoExport{
		t: t, rnd: rand.New(rand.NewSource(20261227)), enc: json.NewEncoder(out),
		funcs: cryptoFuncs(), counts: map[string]int{}, went: map[string]int{},
	}
	x.enc.SetEscapeHTML(false)
	x.ciphers()
	x.keyExchange()
	x.passwords()
	x.signatures()
	x.compress()
	x.multipart()
	return x
}

// cryptoCases is the cases of writeCryptoCases as the host functions take
// them. It leaves out a call with more than 8 KB of arguments, one that Go
// answers otherwise each time, and one of an operand std never passes, which
// Go panics for.
func (x *hostExport) cryptoCases() map[string][][]any {
	var lines bytes.Buffer
	writeCryptoCases(x.t, &lines)
	types := map[string]reflect.Type{}
	for _, b := range slices.Concat(stdlibbindings.RtFuncs(), stdlibbindings.Funcs()) {
		types[b.Name] = reflect.TypeOf(b.Fn)
	}
	cases := map[string][][]any{}
	for line := range bytes.Lines(lines.Bytes()) {
		var c cryptoCase
		if err := json.Unmarshal(line, &c); err != nil {
			x.t.Fatal(err)
		}
		// Its cases say how a stream is read, which no one call answers.
		if len(line) > 16<<10 || c.Name == "compress/host.reader" {
			continue
		}
		var args []any
		for i := range c.Args {
			args = append(args, cryptoArgs(c.Args).value(i, types[c.Name].In(i)))
		}
		answer := func() string {
			got := classify(func() (rt.Value, error) { return x.table[c.Name](rt.NewFrame(x.ctx), args) })
			if got.panic != "" || got.err != nil || got.fault != "" {
				return got.fault
			}
			return x.textOf(got.val)
		}
		if first := answer(); first != "" && first == answer() {
			cases[c.Name] = append(cases[c.Name], args)
		}
	}
	return cases
}

// value is the argument at i of a function that takes a k there.
func (a cryptoArgs) value(i int, k reflect.Type) any {
	switch {
	case k == hostString:
		return a.text(i)
	case k == hostBytes, k == reflect.TypeFor[[]byte]():
		return a.data(i)
	case k == reflect.TypeFor[rt.Option[rt.Bytes]]():
		if a[i] == "none" {
			return rb.Variant("option.Option", "None")
		}
		return rb.Variant("option.Option", "Some", a.data(i))
	default:
		return hBig(a[i])
	}
}

// TestCryptoAnswers checks what the Rust engine made: its keys, signatures,
// sealed and compressed data, as cases whose Want Go's functions must answer.
// It runs only when NOMI_CRYPTO_ANSWERS names the file that the Rust test
// wrote.
func TestCryptoAnswers(t *testing.T) {
	path := os.Getenv("NOMI_CRYPTO_ANSWERS")
	if path == "" {
		t.Skip("checks what the Rust engine's cryptography made; set NOMI_CRYPTO_ANSWERS to the file its test wrote")
	}
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	funcs, counts, total, failed := cryptoFuncs(), map[string]int{}, 0, 0
	for line := range bytes.Lines(data) {
		var c cryptoCase
		if err := json.Unmarshal(line, &c); err != nil {
			t.Fatal(err)
		}
		if funcs[c.Name] == nil {
			t.Fatalf("no function %s", c.Name)
		}
		got := callCrypto(funcs[c.Name], c.Args)
		if !slices.Equal(got, c.Want) {
			if failed++; failed <= 20 {
				t.Errorf("%s(%.300v): got %.300v, want %.300v", c.Name, c.Args, got, c.Want)
			}
		}
		counts[c.Name]++
		total++
	}
	if total == 0 {
		t.Fatal("the file holds no cases")
	}
	t.Logf("%d of %d cases agree: %v", total-failed, total, counts)
}

// cryptoArgs is a case's arguments, read by position.
type cryptoArgs []string

func (a cryptoArgs) bytes(i int) []byte {
	b, err := hex.DecodeString(a[i])
	if err != nil {
		panic(err)
	}
	return b
}

func (a cryptoArgs) data(i int) rt.Bytes { return rt.Bytes(a.bytes(i)) }
func (a cryptoArgs) text(i int) string   { return string(a.bytes(i)) }

func (a cryptoArgs) int(i int) int64 {
	n, err := strconv.ParseInt(a[i], 10, 64)
	if err != nil {
		panic(err)
	}
	return n
}

func (a cryptoArgs) count(i int) uint32 { return uint32(a.int(i)) }

func (a cryptoArgs) big(i int) rt.Int {
	n, ok := new(big.Int).SetString(a[i], 10)
	if !ok {
		panic("not a number: " + a[i])
	}
	return rt.BigIntOf(n)
}

func (a cryptoArgs) option(i int) rt.Option[rt.Bytes] {
	if a[i] == "none" {
		return rt.None[rt.Bytes]()
	}
	return rt.Some(a.data(i))
}

func hexOf[T ~string | ~[]byte](v T) string { return hex.EncodeToString([]byte(v)) }

func okBytes[T ~string | ~[]byte](v T) []string { return []string{"ok", hexOf(v)} }
func okInt(n int64) []string                    { return []string{"ok", strconv.FormatInt(n, 10)} }
func okBool(b bool) []string                    { return []string{"ok", strconv.FormatBool(b)} }

func orNone(b *[]byte) []string {
	if b == nil {
		return []string{"ok", "none"}
	}
	return okBytes(*b)
}

func resultOf(r rt.Result[rt.Bytes, string]) []string {
	if r.Tag != rt.TagOk {
		return []string{"err", hexOf(r.Err)}
	}
	return okBytes(r.Ok)
}

func errorOr(err error, ok []string) []string {
	if err != nil {
		return []string{"err", hexOf(err.Error())}
	}
	return ok
}

// callCrypto is what f answers, or the text it aborts with.
func callCrypto(f func(cryptoArgs) []string, args []string) (want []string) {
	defer func() {
		switch r := recover().(type) {
		case nil:
		case *rt.Error:
			want = []string{"trap", hexOf(r.Msg)}
		default:
			want = []string{"trap", hexOf(fmt.Sprint(r))}
		}
	}()
	return f(args)
}

// cryptoFuncs is each function a case may name, by the host function's name.
// The ones that draw random numbers are here only for their refusals and for
// what others make of them.
func cryptoFuncs() map[string]func(cryptoArgs) []string {
	return map[string]func(cryptoArgs) []string{
		"cipher/host.seal": func(a cryptoArgs) []string {
			return okBytes(stdcipher.Seal(a.int(0), a.bytes(1), a.bytes(2), a.bytes(3), a.bytes(4)))
		},
		"cipher/host.open": func(a cryptoArgs) []string {
			return orNone(stdcipher.Open(a.int(0), a.bytes(1), a.bytes(2), a.bytes(3), a.bytes(4)))
		},
		"cipher/host.aes_ctr": func(a cryptoArgs) []string {
			return okBytes(stdcipher.AESCTR(a.bytes(0), a.bytes(1), a.bytes(2)))
		},

		"key_exchange/host.private_is_valid?": func(a cryptoArgs) []string {
			return okBool(stdcipher.PrivateIsValid(a.int(0), a.bytes(1)))
		},
		"key_exchange/host.public_is_valid?": func(a cryptoArgs) []string {
			return okBool(stdcipher.PublicIsValid(a.int(0), a.bytes(1)))
		},
		"key_exchange/host.public_of": func(a cryptoArgs) []string {
			return okBytes(stdcipher.PublicOf(a.int(0), a.bytes(1)))
		},
		"key_exchange/host.shared_secret": func(a cryptoArgs) []string {
			return orNone(stdcipher.SharedSecret(a.int(0), a.bytes(1), a.bytes(2)))
		},

		"passwords/host.argon2id": func(a cryptoArgs) []string {
			return okBytes(stdpasswords.Argon2id(a.bytes(0), a.bytes(1), a.count(2), a.count(3), a.count(4), a.count(5)))
		},
		"passwords/host.scrypt": func(a cryptoArgs) []string {
			key, err := stdpasswords.Scrypt(a.bytes(0), a.bytes(1), a.count(2), a.count(3), a.count(4), a.count(5))
			return errorOr(err, okBytes(key))
		},
		// A hash has a salt of its own, so a case holds only a refusal.
		"passwords/host.bcrypt_hash": func(a cryptoArgs) []string {
			hash, err := stdpasswords.BcryptHash(a.bytes(0), a.count(1))
			return errorOr(err, okInt(int64(len(hash))))
		},
		"passwords/host.bcrypt_verify": func(a cryptoArgs) []string {
			same, err := stdpasswords.BcryptVerify(a.bytes(0), a.text(1))
			return errorOr(err, okBool(same))
		},
		"passwords/host.bcrypt_cost": func(a cryptoArgs) []string {
			if cost := stdpasswords.BcryptCost(a.text(0)); cost != nil {
				return okInt(*cost)
			}
			return []string{"ok", "none"}
		},

		// A key is random, so a case holds only a refusal.
		"signatures/host.generate_rsa": func(a cryptoArgs) []string {
			return resultOf(stdhttp.SigGenerateRSA(a.big(0)))
		},
		"signatures/host.private_from_der": func(a cryptoArgs) []string {
			return resultOf(stdhttp.SigPrivateFromDER(a.data(0)))
		},
		"signatures/host.private_from_pem": func(a cryptoArgs) []string {
			return resultOf(stdhttp.SigPrivateFromPEM(a.text(0)))
		},
		"signatures/host.private_to_pem": func(a cryptoArgs) []string {
			return okBytes(stdhttp.SigPrivateToPEM(a.data(0)))
		},
		"signatures/host.private_kind": func(a cryptoArgs) []string {
			return okInt(stdhttp.SigPrivateKind(a.data(0)))
		},
		"signatures/host.public_of": func(a cryptoArgs) []string {
			return okBytes(stdhttp.SigPublicOf(a.data(0)))
		},
		"signatures/host.public_from_der": func(a cryptoArgs) []string {
			return resultOf(stdhttp.SigPublicFromDER(a.data(0)))
		},
		"signatures/host.public_from_pem": func(a cryptoArgs) []string {
			return resultOf(stdhttp.SigPublicFromPEM(a.text(0)))
		},
		"signatures/host.public_to_pem": func(a cryptoArgs) []string {
			return okBytes(stdhttp.SigPublicToPEM(a.data(0)))
		},
		"signatures/host.public_kind": func(a cryptoArgs) []string {
			return okInt(stdhttp.SigPublicKind(a.data(0)))
		},
		"signatures/host.ed25519_from_seed": func(a cryptoArgs) []string {
			return resultOf(stdhttp.SigEd25519FromSeed(a.data(0)))
		},
		"signatures/host.ed25519_seed": func(a cryptoArgs) []string {
			return okBytes(stdhttp.SigEd25519Seed(a.data(0)))
		},
		"signatures/host.ed25519_public_from_bytes": func(a cryptoArgs) []string {
			return resultOf(stdhttp.SigEd25519PublicFromBytes(a.data(0)))
		},
		"signatures/host.ed25519_public_bytes": func(a cryptoArgs) []string {
			return okBytes(stdhttp.SigEd25519PublicBytes(a.data(0)))
		},
		"signatures/host.sign": func(a cryptoArgs) []string {
			return okBytes(stdhttp.SigSign(a.data(0), a.int(1), a.data(2)))
		},
		"signatures/host.valid?": func(a cryptoArgs) []string {
			return okBool(stdhttp.SigIsValid(a.data(0), a.int(1), a.data(2), a.data(3)))
		},
		"signatures/host.scheme_kind": func(a cryptoArgs) []string {
			return okInt(stdhttp.SigSchemeKind(a.int(0)))
		},
		"signatures/host.scheme_name": func(a cryptoArgs) []string {
			return okBytes(stdhttp.SigSchemeName(a.int(0)))
		},
		// Encrypted data is random, so a case holds only a refusal.
		"signatures/host.encrypt": func(a cryptoArgs) []string {
			return resultOf(stdhttp.SigEncrypt(a.data(0), a.int(1), a.data(2), a.data(3)))
		},
		"signatures/host.decrypt": func(a cryptoArgs) []string {
			r := stdhttp.SigDecrypt(a.data(0), a.int(1), a.data(2), a.data(3))
			if r.Tag != rt.TagSome {
				return []string{"ok", "none"}
			}
			return okBytes(r.Some)
		},

		// What Rust's encoder writes differs where the compressor chose
		// otherwise; its test compares the rest.
		"compress/host.encode": func(a cryptoArgs) []string {
			return okBytes(stdcompress.Encode(a.int(0), a.data(1), a.int(2), a.text(3), a.text(4), a.big(5), a.big(6), a.option(7)))
		},
		"compress/host.decode": func(a cryptoArgs) []string {
			out, kind, found, reason := stdcompress.Decode(a.int(0), a.data(1), a.big(2), a.option(3))
			return failureOr(kind, found, reason, hexOf(out))
		},
		"compress/host.gzip_header": func(a cryptoArgs) []string {
			name, comment, modified, os, kind, found, reason := stdcompress.GzipHeader(a.data(0), a.big(1))
			return failureOr(kind, found, reason, hexOf(name), hexOf(comment), fmt.Sprint(modified), fmt.Sprint(os))
		},
		"compress/host.decode_at": func(a cryptoArgs) []string {
			out, end, kind, found, reason := stdcompress.DecodeAt(a.int(0), a.data(1), a.big(2), a.big(3), a.option(4))
			return failureOr(kind, found, reason, hexOf(out), fmt.Sprint(end))
		},
		"compress/host.reader": readerEvents,

		"http/host.parse_multipart": func(a cryptoArgs) []string {
			r := stdhttp.ParseMultipart(a.text(0), a.data(1))
			if r.Tag != rt.TagOk {
				return []string{"err", hexOf(r.Err)}
			}
			want := []string{"ok"}
			for l := r.Ok; l != nil; l = l.Tail {
				want = append(want, hexOf(l.Head))
			}
			return want
		},
	}
}

func failureOr(kind, found int64, reason string, ok ...string) []string {
	if kind != 0 {
		return []string{"err", fmt.Sprint(kind), fmt.Sprint(found), hexOf(reason)}
	}
	return append([]string{"ok"}, ok...)
}

// readerEvents runs a decoding reader and answers what happened in order: "s"
// for a read of its source, "p" and a size for a piece it answered, "f" for
// the source's own failure, and how it ended. The arguments are the format,
// the data, how much the source gives at once, the dictionary, and which read
// of the source fails, or -1.
func readerEvents(a cryptoArgs) []string {
	data, size, fails := a.bytes(1), int(a.int(2)), a.int(4)
	events := []string{"ok"}
	reads := int64(0)
	source := rt.ReaderFromFn(func(*rt.Frame) rt.Result[rt.Option[rt.Bytes], rt.IOError] {
		events = append(events, "s")
		if reads++; reads-1 == fails {
			return rt.Err[rt.Option[rt.Bytes]](rt.IOError{Tag: rt.TagIOTimedOut})
		}
		if len(data) == 0 {
			return rt.Ok[rt.Option[rt.Bytes], rt.IOError](rt.None[rt.Bytes]())
		}
		n := min(size, len(data))
		chunk := rt.Bytes(data[:n])
		data = data[n:]
		return rt.Ok[rt.Option[rt.Bytes], rt.IOError](rt.Some(chunk))
	})
	r := stdcompress.Reader(a.int(0), source, a.option(3))
	fr := rt.NewFrame(context.Background())
	for failures := 0; failures < 3; {
		chunk := rt.ReaderRead(fr, r, rt.SmallInt(1<<20))
		switch {
		case chunk.Tag == rt.TagOk && chunk.Ok.Tag == rt.TagSome:
			events = append(events, "p"+strconv.Itoa(len(chunk.Ok.Some)))
			continue
		case chunk.Tag == rt.TagOk:
			return append(events, "end")
		case chunk.Err.Tag == rt.TagIOTimedOut:
			events = append(events, "f")
		case chunk.Err.Tag == rt.TagIOTruncated:
			events = append(events, "truncated "+chunk.Err.Path)
		default:
			events = append(events, "corrupt "+chunk.Err.Path+" "+chunk.Err.Reason)
		}
		failures++
	}
	return events
}

type cryptoExport struct {
	t      *testing.T
	rnd    *rand.Rand
	enc    *json.Encoder
	funcs  map[string]func(cryptoArgs) []string
	counts map[string]int
	went   map[string]int
}

// call writes a case of name and answers how it went.
func (x *cryptoExport) call(name string, args ...any) []string {
	x.t.Helper()
	c := cryptoCase{Name: name, Args: []string{}}
	for _, arg := range args {
		switch arg := arg.(type) {
		case []byte:
			c.Args = append(c.Args, hexOf(arg))
		case rt.Bytes:
			c.Args = append(c.Args, hexOf(arg))
		case string:
			c.Args = append(c.Args, hexOf(arg))
		case nil:
			c.Args = append(c.Args, "none")
		default:
			c.Args = append(c.Args, fmt.Sprint(arg))
		}
	}
	c.Want = callCrypto(x.funcs[name], c.Args)
	if err := x.enc.Encode(c); err != nil {
		x.t.Fatal(err)
	}
	x.counts[name]++
	x.went[c.Want[0]]++
	return c.Want
}

// made is the bytes a call answered.
func (x *cryptoExport) made(want []string) []byte {
	x.t.Helper()
	if want[0] != "ok" {
		x.t.Fatalf("%v", want)
	}
	return cryptoArgs(want).bytes(1)
}

func (x *cryptoExport) bytes(n int) []byte {
	b := make([]byte, n)
	x.rnd.Read(b)
	return b
}

// words is n bytes of text that compresses.
func (x *cryptoExport) words(n int) []byte {
	words := []string{"nomi ", "stream ", "value ", "the ", "compress ", "\n", "aaaaaaaa", "é"}
	var out []byte
	for len(out) < n {
		out = append(out, words[x.rnd.Intn(len(words))]...)
		if x.rnd.Intn(20) == 0 {
			out = append(out, x.bytes(x.rnd.Intn(40))...)
		}
	}
	return out[:n]
}

// mutated is b with one change: a bit, a byte, a piece lost, repeated or put
// in, or its end lost.
func (x *cryptoExport) mutated(b []byte) []byte {
	b = slices.Clone(b)
	if len(b) == 0 {
		return x.bytes(1)
	}
	at := x.rnd.Intn(len(b))
	// The start of an encoding decides most of how it is read.
	if x.rnd.Intn(2) == 0 {
		at = x.rnd.Intn(min(len(b), 40))
	}
	piece := min(len(b)-at, 1+x.rnd.Intn(4))
	switch x.rnd.Intn(7) {
	case 0:
		b[at] ^= 1 << x.rnd.Intn(8)
	case 1:
		b[at] = byte(x.rnd.Intn(256))
	case 2:
		b = slices.Delete(b, at, at+piece)
	case 3:
		b = slices.Insert(b, at, slices.Clone(b[at:at+piece])...)
	case 4:
		b = slices.Insert(b, at, x.bytes(piece)...)
	case 5:
		b = b[:at]
	case 6:
		b[at] += byte(x.rnd.Intn(5)) - 2
	}
	return b
}

func (x *cryptoExport) ciphers() {
	engines := []struct{ keys, nonce, tag []int }{
		{[]int{16, 24, 32}, []int{12}, []int{16}},
		{[]int{32}, []int{12}, []int{16}},
		{[]int{32}, []int{24}, []int{16}},
		{[]int{32, 48, 56, 64}, []int{16}, []int{16, 24, 32}},
	}
	sizes := []int{0, 1, 15, 16, 17, 31, 32, 33, 64, 100, 1000, 5000}
	for engine, e := range engines {
		for _, size := range e.keys {
			for _, n := range sizes {
				for _, associated := range []int{0, 1, 16, 45} {
					key, nonce, extra := x.bytes(size), x.bytes(e.nonce[0]), x.bytes(associated)
					plain := x.bytes(n)
					want := x.call("cipher/host.seal", engine, key, nonce, plain, extra)
					if want[0] != "ok" {
						continue
					}
					sealed := x.made(want)
					x.call("cipher/host.open", engine, key, nonce, sealed, extra)
					x.call("cipher/host.open", engine, key, nonce, x.mutated(sealed), extra)
					x.call("cipher/host.open", engine, key, nonce, sealed, x.mutated(extra))
					x.call("cipher/host.open", engine, key, x.bytes(len(nonce)), sealed, extra)
					x.call("cipher/host.open", engine, key, nonce, sealed[:x.rnd.Intn(len(sealed))], extra)
				}
			}
		}
		for _, wrong := range []int{0, 5, 16, 24, 31, 33, 40} {
			x.call("cipher/host.seal", engine, x.bytes(wrong), x.bytes(e.nonce[0]), x.bytes(9), x.bytes(3))
			x.call("cipher/host.open", engine, x.bytes(wrong), x.bytes(e.nonce[0]), x.bytes(40), x.bytes(3))
			x.call("cipher/host.seal", engine, x.bytes(e.keys[0]), x.bytes(wrong), x.bytes(9), x.bytes(3))
			x.call("cipher/host.open", engine, x.bytes(e.keys[0]), x.bytes(wrong), x.bytes(40), x.bytes(3))
		}
	}
	x.call("cipher/host.seal", 4, x.bytes(16), x.bytes(12), x.bytes(9), x.bytes(3))
	x.call("cipher/host.open", -1, x.bytes(16), x.bytes(12), x.bytes(9), x.bytes(3))
	for _, size := range []int{0, 15, 16, 24, 32, 33} {
		for _, n := range sizes {
			x.call("cipher/host.aes_ctr", x.bytes(size), x.bytes(16), x.bytes(n))
		}
		x.call("cipher/host.aes_ctr", x.bytes(size), x.bytes(12), x.bytes(8))
		x.call("cipher/host.aes_ctr", x.bytes(size), bytes.Repeat([]byte{0xff}, 16), x.bytes(70))
	}
}

// orders are the orders of the curves std/key_exchange numbers 1 to 3.
var orders = []string{
	"ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
	"ffffffffffffffffffffffffffffffffffffffffffffffffc7634d81f4372ddf581a0db248b0a77aecec196accc52973",
	"01fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffa51868783bf2f966b7fcc0148f709a5d03bb5c9b8899c47aebb6fb71e91386409",
}

// nearOrder is an order plus n, in as many bytes.
func nearOrder(order string, n int64) []byte {
	b := mustHex(order)
	v := new(big.Int).SetBytes([]byte(b))
	return v.Add(v, big.NewInt(n)).FillBytes(make([]byte, len(b)))
}

func (x *cryptoExport) keyExchange() {
	const valid, public = "key_exchange/host.private_is_valid?", "key_exchange/host.public_is_valid?"
	const publicOf, secret = "key_exchange/host.public_of", "key_exchange/host.shared_secret"
	for curve := range 4 {
		var privates, publics [][]byte
		for range 12 {
			key := stdcipher.Generate(int64(curve))
			x.call(valid, curve, key)
			privates = append(privates, key)
			publics = append(publics, x.made(x.call(publicOf, curve, key)))
		}
		for i, private := range privates {
			for _, theirs := range publics[i:] {
				x.call(secret, curve, private, theirs)
			}
			for range 20 {
				x.call(valid, curve, x.mutated(private))
				theirs := x.mutated(publics[i])
				x.call(public, curve, theirs)
				x.call(secret, curve, private, theirs)
			}
			x.call(public, curve, publics[i])
			compressed := append([]byte{2 + byte(i&1)}, publics[i][1:(1+len(publics[i]))/2]...)
			x.call(public, curve, compressed)
			x.call(public, curve, append([]byte{6}, publics[i][1:]...))
		}
		for _, n := range []int{0, 1, 31, 32, 33, 48, 65, 66, 67, 97, 133} {
			x.call(valid, curve, make([]byte, n))
			x.call(public, curve, make([]byte, n))
			x.call(publicOf, curve, bytes.Repeat([]byte{1}, n))
			x.call(publicOf, curve, bytes.Repeat([]byte{0xff}, n))
		}
		if curve > 0 {
			for n := int64(-2); n < 3; n++ {
				x.call(valid, curve, nearOrder(orders[curve-1], n))
				x.call(publicOf, curve, nearOrder(orders[curve-1], n))
			}
		}
	}
	// The X25519 points of low order, and one with its top bit set.
	for _, point := range []string{
		"0000000000000000000000000000000000000000000000000000000000000000",
		"0100000000000000000000000000000000000000000000000000000000000000",
		"e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800",
		"5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157",
		"ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
		"edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
		"eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
		"0900000000000000000000000000000000000000000000000000000000000080",
	} {
		x.call(secret, 0, x.bytes(32), mustHex(point))
	}
	for _, curve := range []int{-1, 4} {
		x.call(valid, curve, x.bytes(32))
		x.call(public, curve, x.bytes(32))
		x.call(publicOf, curve, x.bytes(32))
		x.call(secret, curve, x.bytes(32), x.bytes(32))
	}
}

func (x *cryptoExport) passwords() {
	const argon, scrypt = "passwords/host.argon2id", "passwords/host.scrypt"
	const hash, verify, cost = "passwords/host.bcrypt_hash", "passwords/host.bcrypt_verify", "passwords/host.bcrypt_cost"
	for passes := 1; passes < 4; passes++ {
		for _, memory := range []int{0, 1, 8, 31, 32, 64, 100, 257} {
			for _, lanes := range []int{1, 2, 3, 4, 7} {
				length := []int{4, 16, 32, 63, 64, 65, 100, 128, 200}[x.rnd.Intn(9)]
				x.call(argon, x.bytes(x.rnd.Intn(40)), x.bytes(x.rnd.Intn(24)), passes, memory, lanes, length)
			}
		}
	}
	x.call(argon, x.words(300), x.words(300), 1, 64, 255, 32)
	x.call(argon, "p", "saltsalt", 0, 64, 1, 32)
	x.call(argon, "p", "saltsalt", 1, 64, 0, 32)
	x.call(argon, "p", "saltsalt", 1, 64, 256, 32)
	x.call(argon, "p", "saltsalt", 1, 64, 257, 32)
	for logCost := range 8 {
		for _, block := range []int{0, 1, 2, 8} {
			for _, parallel := range []int{0, 1, 3} {
				x.call(scrypt, x.bytes(x.rnd.Intn(80)), x.bytes(x.rnd.Intn(80)), logCost, block, parallel, []int{1, 4, 32, 64, 100}[x.rnd.Intn(5)])
			}
		}
	}
	for _, p := range [][3]int64{{10, 1 << 15, 1 << 15}, {62, 1, 1}, {63, 1, 1}, {64, 1, 1}, {4000, 1, 1}, {55, 8, 1}, {61, 8, 1}, {1, 1 << 31, 1}} {
		x.call(scrypt, "p", "s", p[0], p[1], p[2], 32)
	}

	x.call(hash, bytes.Repeat([]byte("a"), 73), 4)
	x.call(hash, bytes.Repeat([]byte("a"), 73), 99)
	x.call(hash, "a", 32)
	x.call(hash, "a", 4_000_000_000)
	var hashes []string
	for _, password := range []string{"", "a", "correct horse", "naïve", strings.Repeat("x", 71), strings.Repeat("y", 72), "nul\x00inside"} {
		stored, err := stdpasswords.BcryptHash([]byte(password), 4)
		if err != nil {
			x.t.Fatal(err)
		}
		hashes = append(hashes, stored)
		x.call(verify, password, stored)
		x.call(verify, password+"!", stored)
		x.call(verify, password, strings.Replace(stored, "$2a$", "$2b$", 1))
		x.call(verify, password, strings.Replace(stored, "$2a$", "$2y$", 1))
		x.call(verify, password, strings.Replace(stored, "$2a$", "$1a$", 1))
		x.call(verify, password, stored+"trailing")
		x.call(verify, password, stored[:7]+"\n"+stored[7:])
	}
	for _, stored := range hashes {
		x.call(cost, stored)
		for range 60 {
			changed := strings.ToValidUTF8(string(x.mutated([]byte(stored))), "é")
			// A larger cost takes minutes, and says nothing more.
			if n := stdpasswords.BcryptCost(changed); n != nil && *n > 8 {
				x.call(cost, changed)
				continue
			}
			x.call(cost, changed)
			x.call(verify, "a", changed)
		}
		for n := range 60 {
			x.call(cost, stored[:n])
			x.call(verify, "a", stored[:n])
		}
	}
	for _, text := range []string{"$2a$03$", "$2a$32$", "$2a$xx$", "$2a$-4$", "$2a$+4$", "$3a$04$", "$2$04$", "$2ab04$", "2a$04$"} {
		for _, rest := range []string{hashes[1][7:], strings.Repeat("*", 53), strings.Repeat(".", 60)} {
			x.call(cost, text+rest)
			x.call(verify, "a", text+rest)
		}
	}
}

// The ASN.1 of the keys x.signatures makes itself.
type (
	testPrime struct{ Prime, Exp, Coeff *big.Int }
	testRSA   struct {
		Version       int
		N, E, D, P, Q *big.Int
		Dp, Dq, Qinv  *big.Int    `asn1:"optional"`
		More          []testPrime `asn1:"optional,omitempty"`
	}
	testAlgorithm struct {
		OID        asn1.ObjectIdentifier
		Parameters asn1.RawValue `asn1:"optional"`
	}
	testPKCS8 struct {
		Version   int
		Algorithm testAlgorithm
		Key       []byte
	}
	testSEC1 struct {
		Version int
		Key     []byte
		Curve   asn1.ObjectIdentifier `asn1:"optional,explicit,tag:0"`
		Public  asn1.BitString        `asn1:"optional,explicit,tag:1"`
	}
	testPKIX struct {
		Algorithm testAlgorithm
		Key       asn1.BitString
	}
	testRSAPublic struct{ N, E *big.Int }
)

func (x *cryptoExport) der(v any) []byte {
	x.t.Helper()
	b, err := asn1.Marshal(v)
	if err != nil {
		x.t.Fatal(err)
	}
	return b
}

var (
	oidRSA     = asn1.ObjectIdentifier{1, 2, 840, 113549, 1, 1, 1}
	oidEC      = asn1.ObjectIdentifier{1, 2, 840, 10045, 2, 1}
	oidDSA     = asn1.ObjectIdentifier{1, 2, 840, 10040, 4, 1}
	oidX25519  = asn1.ObjectIdentifier{1, 3, 101, 110}
	oidEd25519 = asn1.ObjectIdentifier{1, 3, 101, 112}
	oidMLDSA   = asn1.ObjectIdentifier{2, 16, 840, 1, 101, 3, 4, 3}
	oidCurves  = []asn1.ObjectIdentifier{{1, 3, 132, 0, 33}, {1, 2, 840, 10045, 3, 1, 7}, {1, 3, 132, 0, 34}, {1, 3, 132, 0, 35}, {1, 3, 132, 0, 10}}
)

const (
	privateDER, privatePEM = "signatures/host.private_from_der", "signatures/host.private_from_pem"
	publicDER, publicPEM   = "signatures/host.public_from_der", "signatures/host.public_from_pem"
)

func pemOf(kind string, der []byte) string {
	return string(pem.EncodeToMemory(&pem.Block{Type: kind, Bytes: der}))
}

// private reads der each way a private key is read, and answers its PKCS #8
// when it is one.
func (x *cryptoExport) private(der []byte) []byte {
	want := x.call(privateDER, der)
	for _, kind := range []string{"PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"} {
		x.call(privatePEM, pemOf(kind, der))
	}
	if want[0] != "ok" {
		return nil
	}
	return x.made(want)
}

func (x *cryptoExport) public(der []byte) []byte {
	want := x.call(publicDER, der)
	x.call(publicPEM, pemOf("PUBLIC KEY", der))
	x.call(publicPEM, pemOf("RSA PUBLIC KEY", der))
	if want[0] != "ok" {
		return nil
	}
	return x.made(want)
}

func (x *cryptoExport) prime(bits int) *big.Int {
	for {
		p := new(big.Int).Rand(x.rnd, new(big.Int).Lsh(big.NewInt(1), uint(bits)))
		p.SetBit(p, bits-1, 1).SetBit(p, bits-2, 1).SetBit(p, 0, 1)
		if p.ProbablyPrime(20) {
			return p
		}
	}
}

// rsaOf is the key of these primes, whose public exponent is e.
func rsaOf(e int64, primes ...*big.Int) *testRSA {
	one, n, phi := big.NewInt(1), big.NewInt(1), big.NewInt(1)
	for _, p := range primes {
		n.Mul(n, p)
		phi.Mul(phi, new(big.Int).Sub(p, one))
	}
	k := &testRSA{N: n, E: big.NewInt(e), P: primes[0], Q: primes[1]}
	if k.D = new(big.Int).ModInverse(k.E, phi); k.D == nil {
		return nil
	}
	less := func(p *big.Int) *big.Int { return new(big.Int).Mod(k.D, new(big.Int).Sub(p, one)) }
	k.Dp, k.Dq, k.Qinv = less(k.P), less(k.Q), new(big.Int).ModInverse(k.Q, k.P)
	product := new(big.Int).Mul(k.P, k.Q)
	for _, p := range primes[2:] {
		k.Version = 1
		k.More = append(k.More, testPrime{p, less(p), new(big.Int).ModInverse(product, p)})
		product.Mul(product, p)
	}
	return k
}

func (x *cryptoExport) goodRSA(e int64, bits ...int) *testRSA {
	for {
		var primes []*big.Int
		for _, n := range bits {
			primes = append(primes, x.prime(n))
		}
		if k := rsaOf(e, primes...); k != nil {
			return k
		}
	}
}

// oddRSA is each way a key's numbers can be wrong, one at a time.
func (x *cryptoExport) oddRSA(good *testRSA) []*testRSA {
	var odd []*testRSA
	add := func(change func(k *testRSA)) {
		k := *good
		k.More = slices.Clone(good.More)
		change(&k)
		odd = append(odd, &k)
	}
	fields := func(k *testRSA) []**big.Int {
		return []**big.Int{&k.N, &k.E, &k.D, &k.P, &k.Q, &k.Dp, &k.Dq, &k.Qinv}
	}
	wrong := func(v *big.Int) []*big.Int {
		plus := func(n int64) *big.Int { return new(big.Int).Add(v, big.NewInt(n)) }
		return []*big.Int{
			big.NewInt(0), big.NewInt(-1), big.NewInt(1), big.NewInt(2), big.NewInt(3), plus(1), plus(2), plus(-1),
			plus(-2), new(big.Int).Neg(v), new(big.Int).Lsh(v, 1), new(big.Int).Lsh(v, 70), new(big.Int).Rsh(v, 1),
			new(big.Int).Mul(v, big.NewInt(3)), good.N,
		}
	}
	for i, field := range fields(good) {
		for _, v := range wrong(*field) {
			add(func(k *testRSA) { *fields(k)[i] = v })
			add(func(k *testRSA) { *fields(k)[i] = v; k.Dp, k.Dq, k.Qinv = nil, nil, nil })
		}
	}
	add(func(k *testRSA) { k.Dp, k.Dq, k.Qinv = nil, nil, nil })
	add(func(k *testRSA) { k.Qinv = nil })
	add(func(k *testRSA) { k.P, k.Q = k.Q, k.P })
	add(func(k *testRSA) { k.P, k.Q = k.Q, k.P; k.Dp, k.Dq, k.Qinv = nil, nil, nil })
	add(func(k *testRSA) { k.Q = k.P })
	add(func(k *testRSA) { k.Q = k.P; k.Dp, k.Dq, k.Qinv = nil, nil, nil })
	add(func(k *testRSA) { k.D = new(big.Int).Add(k.D, new(big.Int).Sub(k.P, big.NewInt(1))) })
	add(func(k *testRSA) { k.E = big.NewInt(1 << 31) })
	add(func(k *testRSA) { k.E = big.NewInt(1<<31 + 1) })
	add(func(k *testRSA) { k.E = new(big.Int).Lsh(big.NewInt(1), 64) })
	for _, version := range []int{-1, 1, 2} {
		add(func(k *testRSA) { k.Version = version })
	}
	for i := range good.More {
		for _, v := range append(wrong(good.More[i].Prime), good.P) {
			add(func(k *testRSA) { k.More[i].Prime = v })
		}
		add(func(k *testRSA) { k.More[i].Exp = big.NewInt(-7) })
	}
	return odd
}

func (x *cryptoExport) signatures() {
	null := asn1.NullRawValue
	raw := func(v any) asn1.RawValue { return asn1.RawValue{FullBytes: x.der(v)} }
	wrapped := func(oid asn1.ObjectIdentifier, parameters asn1.RawValue, key []byte) []byte {
		return x.der(testPKCS8{0, testAlgorithm{oid, parameters}, key})
	}
	exposed := func(oid asn1.ObjectIdentifier, parameters asn1.RawValue, key []byte) []byte {
		return x.der(testPKIX{testAlgorithm{oid, parameters}, asn1.BitString{Bytes: key, BitLength: 8 * len(key)}})
	}
	var none asn1.RawValue

	// The keys that work, by kind, and every encoding that is read.
	keys := map[int64][][]byte{0: {[]byte(stdhttp.SigGenerateEd25519()), []byte(sigEdPriv)}}
	var privates, publics [][]byte
	for kind := int64(1); kind < 4; kind++ {
		for range 3 {
			der := []byte(stdhttp.SigGenerateECDSA(kind))
			keys[kind] = append(keys[kind], der)
			var outer testPKCS8
			if _, err := asn1.Unmarshal(der, &outer); err != nil {
				x.t.Fatal(err)
			}
			var inner testSEC1
			if _, err := asn1.Unmarshal(outer.Key, &inner); err != nil {
				x.t.Fatal(err)
			}
			inner.Curve = oidCurves[kind]
			privates = append(privates, x.der(inner))
		}
	}
	many := x.goodRSA(65537, 512, 512, 512, 512)
	rsaKeys := []*testRSA{
		x.goodRSA(65537, 1024, 1024), x.goodRSA(3, 1024, 1024), x.goodRSA(65537, 512, 512), x.goodRSA(65537, 513, 512),
		x.goodRSA(1<<31-1, 700, 500), x.goodRSA(65537, 515, 514), x.goodRSA(65537, 400, 400, 400), many,
	}
	small := []*testRSA{x.goodRSA(65537, 256, 256), x.goodRSA(65537, 340, 300, 380)}
	for _, k := range slices.Concat(rsaKeys, small) {
		plain := x.der(*k)
		privates = append(privates, plain)
		keys[4] = append(keys[4], wrapped(oidRSA, null, plain))
		publics = append(publics, x.der(testRSAPublic{k.N, k.E}))
	}
	keys[4] = append(keys[4], []byte(sigRSA))
	seed := x.bytes(32)
	privates = append(privates,
		wrapped(oidX25519, none, x.der(seed)),
		wrapped(append(slices.Clone(oidMLDSA), 17), none, append([]byte{0x80, 32}, seed...)),
		wrapped(append(slices.Clone(oidMLDSA), 18), none, append([]byte{0x80, 32}, seed...)),
		x.der(testSEC1{Version: 1, Key: x.bytes(28), Curve: oidCurves[0]}))
	for kind := range int64(5) {
		for _, der := range keys[kind] {
			privates = append(privates, der)
			x.call("signatures/host.private_kind", der)
			x.call("signatures/host.private_to_pem", der)
			x.call("signatures/host.ed25519_seed", der)
			public := x.made(x.call("signatures/host.public_of", der))
			publics = append(publics, public)
			x.call("signatures/host.public_kind", public)
			x.call("signatures/host.public_to_pem", public)
			x.call("signatures/host.ed25519_public_bytes", public)
		}
	}
	dsa := raw([]*big.Int{x.prime(256), x.prime(100), big.NewInt(7)})
	publics = append(publics,
		exposed(oidX25519, none, seed), exposed(oidDSA, dsa, x.der(big.NewInt(99))),
		exposed(append(slices.Clone(oidMLDSA), 17), none, x.bytes(1312)),
		exposed(append(slices.Clone(oidMLDSA), 18), none, x.bytes(1952)),
		exposed(append(slices.Clone(oidMLDSA), 19), none, x.bytes(2592)))
	for _, point := range []string{
		"04b70e0cbd6bb4bf7f321390b94a03c1d356c21122343280d6115c1d21bd376388b5f723fb4c22dfe6cd4375a05a07476444d5819985007e34",
		"04b70e0cbd6bb4bf7f321390b94a03c1d356c21122343280d6115c1d21bd376388b5f723fb4c22dfe6cd4375a05a07476444d5819985007e35",
	} {
		publics = append(publics, exposed(oidEC, raw(oidCurves[0]), []byte(mustHex(point))))
	}
	for _, der := range privates {
		x.private(der)
		for range 40 {
			x.private(x.mutated(der))
		}
		x.private(append(slices.Clone(der), 0))
	}
	for _, der := range publics {
		x.public(der)
		for range 40 {
			x.public(x.mutated(der))
		}
		x.public(append(slices.Clone(der), 0))
	}

	x.oddKeys(wrapped, exposed, raw, small)
	x.pems(privates, publics)
	x.signing(keys)
	x.encryption(rsaKeys, small)

	for code := -1; code < 14; code++ {
		x.call("signatures/host.scheme_kind", code)
		x.call("signatures/host.scheme_name", code)
	}
	for _, n := range []int{0, 1, 31, 32, 33, 64} {
		x.call("signatures/host.ed25519_from_seed", x.bytes(n))
		x.call("signatures/host.ed25519_public_from_bytes", x.bytes(n))
	}
	for _, bits := range []string{"0", "-1", "1024", "2047", "8193", "9223372036854775807", "123456789012345678901234567890", "-99999999999999999999"} {
		n, _ := new(big.Int).SetString(bits, 10)
		x.call("signatures/host.generate_rsa", n)
	}
}

// oddKeys reads keys whose encoding is well formed and whose content is not.
func (x *cryptoExport) oddKeys(
	wrapped, exposed func(asn1.ObjectIdentifier, asn1.RawValue, []byte) []byte,
	raw func(any) asn1.RawValue, small []*testRSA,
) {
	null := asn1.NullRawValue
	var none asn1.RawValue
	tiny := []*testRSA{x.goodRSA(3, 8, 9), x.goodRSA(17, 16, 16), x.goodRSA(65537, 32, 32), x.goodRSA(65537, 128, 128)}
	close := x.prime(256)
	for next := new(big.Int).Add(close, big.NewInt(2)); ; next.Add(next, big.NewInt(2)) {
		if next.ProbablyPrime(20) {
			if k := rsaOf(65537, next, close); k != nil {
				tiny = append(tiny, k)
				break
			}
		}
	}
	// A key whose private exponent is short.
	short := x.goodRSA(65537, 256, 256)
	one := big.NewInt(1)
	phi := new(big.Int).Mul(new(big.Int).Sub(short.P, one), new(big.Int).Sub(short.Q, one))
	short.D = big.NewInt(65537)
	short.E = new(big.Int).ModInverse(short.D, phi)
	tiny = append(tiny, short)
	for _, good := range slices.Concat(small, tiny) {
		for i, k := range append(x.oddRSA(good), good) {
			der := x.der(*k)
			if i%3 == 0 {
				x.private(wrapped(oidRSA, null, der))
			}
			x.call(privatePEM, pemOf("RSA PRIVATE KEY", der))
			if k.N != nil && k.E != nil {
				public := x.der(testRSAPublic{k.N, k.E})
				x.call(publicPEM, pemOf("RSA PUBLIC KEY", public))
				x.call(publicPEM, pemOf("PUBLIC KEY", exposed(oidRSA, null, public)))
			}
		}
	}

	orders := append([]string{"ffffffffffffffffffffffffffff16a2e0b8f03e13dd29455c5c2a3d"}, orders...)
	for i, order := range orders {
		var scalars [][]byte
		size := len(mustHex(order))
		for n := int64(-2); n < 3; n++ {
			scalars = append(scalars, nearOrder(order, n))
		}
		scalars = append(scalars, nil, []byte{0}, []byte{1}, []byte{7, 7, 7}, make([]byte, size), make([]byte, size+4),
			bytes.Repeat([]byte{0xff}, size), append(make([]byte, 5), x.bytes(size-1)...), append([]byte{1}, x.bytes(size)...))
		if i == 3 {
			twice := new(big.Int).SetBytes([]byte(mustHex(order)))
			scalars = append(scalars, twice.Lsh(twice, 1).FillBytes(make([]byte, size)))
		}
		for _, scalar := range scalars {
			for _, version := range []int{1, 0, 2} {
				for _, curve := range []asn1.ObjectIdentifier{oidCurves[i], oidCurves[4], nil} {
					key := testSEC1{Version: version, Key: scalar, Curve: curve}
					x.private(x.der(key))
					if version == 1 {
						x.private(wrapped(oidEC, raw(oidCurves[i]), x.der(key)))
						x.private(wrapped(oidEC, raw(oidCurves[4]), x.der(key)))
						x.private(wrapped(oidEC, null, x.der(key)))
						x.private(wrapped(oidEC, none, x.der(key)))
					}
				}
			}
		}
	}
	for _, oid := range []asn1.ObjectIdentifier{oidEd25519, oidX25519, oidDSA, oidRSA, append(slices.Clone(oidMLDSA), 17), append(slices.Clone(oidMLDSA), 19), {2, 999, 1 << 30}, {1, 2}} {
		for _, parameters := range []asn1.RawValue{none, null, raw(7), raw(oidCurves[1])} {
			for _, key := range [][]byte{
				nil, {4}, {4, 0}, {5, 0}, {0x30, 0}, {0x80}, x.der(x.bytes(31)), x.der(x.bytes(32)), x.der(x.bytes(33)),
				append(x.der(x.bytes(32)), 1), append([]byte{0x80, 32}, x.bytes(32)...), append([]byte{0x80, 33}, x.bytes(32)...),
				append([]byte{0x80, 32}, x.bytes(31)...), append([]byte{0x77, 32}, x.bytes(32)...), x.bytes(32), x.bytes(1312),
			} {
				x.private(wrapped(oid, parameters, key))
				x.public(exposed(oid, parameters, key))
			}
		}
	}
	for i := range 4 {
		size := []int{28, 32, 48, 66}[i]
		for _, point := range [][]byte{
			nil, {0}, {4}, append([]byte{4}, make([]byte, 2*size)...), append([]byte{4}, bytes.Repeat([]byte{0xff}, 2*size)...),
			append([]byte{4}, x.bytes(2*size)...), append([]byte{2}, x.bytes(size)...), append([]byte{4}, x.bytes(size)...),
		} {
			for _, parameters := range []asn1.RawValue{raw(oidCurves[i]), raw(oidCurves[4]), null, none} {
				x.public(exposed(oidEC, parameters, point))
			}
		}
	}
	for _, key := range [][]byte{
		x.der(testRSAPublic{big.NewInt(-5), big.NewInt(3)}), x.der(testRSAPublic{big.NewInt(0), big.NewInt(3)}),
		x.der(testRSAPublic{big.NewInt(35), big.NewInt(0)}), x.der(testRSAPublic{big.NewInt(35), big.NewInt(-3)}),
		x.der(testRSAPublic{big.NewInt(35), big.NewInt(1 << 31)}), x.der(testRSAPublic{big.NewInt(35), big.NewInt(1 << 62)}),
		x.der(testRSAPublic{big.NewInt(35), new(big.Int).Lsh(one, 63)}), x.der(testRSAPublic{big.NewInt(35), new(big.Int).Lsh(one, 90)}),
	} {
		x.public(key)
		x.public(exposed(oidRSA, null, key))
		x.public(exposed(oidRSA, none, key))
	}
	// A key whose bits do not end on a byte.
	x.public(x.der(testPKIX{testAlgorithm{oidEd25519, none}, asn1.BitString{Bytes: append(x.bytes(32), 0x80), BitLength: 257}}))
	x.public(x.der(testPKIX{testAlgorithm{oidEd25519, none}, asn1.BitString{Bytes: append(x.bytes(31), 0x80), BitLength: 249}}))
	for _, numbers := range [][]*big.Int{{one, one}, {one, one, big.NewInt(0)}, {one, one, big.NewInt(-1)}, {one, one, one, one}} {
		x.public(exposed(oidDSA, raw(numbers), x.der(one)))
		x.public(exposed(oidDSA, raw(numbers), x.der(big.NewInt(-1))))
	}
}

// pems reads text around, between and inside PEM blocks.
func (x *cryptoExport) pems(privates, publics [][]byte) {
	private, public := pemOf("PRIVATE KEY", []byte(sigEdPriv)), pemOf("PUBLIC KEY", []byte(sigEdPub))
	other := pemOf("CERTIFICATE", x.bytes(100))
	encrypted := string(pem.EncodeToMemory(&pem.Block{Type: "RSA PRIVATE KEY", Bytes: x.bytes(64), Headers: map[string]string{"Proc-Type": "4,ENCRYPTED", "DEK-Info": "AES-128-CBC,00"}}))
	headed := string(pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: []byte(sigEdPriv), Headers: map[string]string{"Note": "a: b"}}))
	begin, end := "-----BEGIN PRIVATE KEY-----", "-----END PRIVATE KEY-----"
	body := strings.TrimSuffix(strings.TrimPrefix(private, begin+"\n"), "\n"+end+"\n")
	texts := []string{
		"", "no key", private, public, other, encrypted, headed, private + public, other + private + public, public + private,
		encrypted + private, private + encrypted, pemOf("ENCRYPTED PRIVATE KEY", x.bytes(40)), "text before\n" + private + "text after",
		strings.ReplaceAll(private, "\n", "\r\n"), strings.ReplaceAll(public, "\n", "\r\n"), " " + private, "x" + private, "\n\n" + private,
		strings.TrimSpace(private), begin + "\n" + body + "\n-----END PUBLIC KEY-----\n", begin + "\n" + body + "\n" + end + " \t\n",
		begin + "\n" + body + "\n" + end + "x\n", begin + "\n" + end + "\n", begin + "\n\n" + end + "\n", begin + body + "\n" + end + "\n",
		begin + "\n" + body[:20] + " \t" + body[20:] + "\n" + end, begin + "\n" + body + "=\n" + end + "\n", begin + "\n" + body[:9] + "\n" + end + "\n",
		begin + "\nA: b\n\n" + body + "\n" + end + "\n", begin + "\nA: b\n" + body + "\n" + end + "\n", begin + "\nDEK-Info: x\n\n" + body + "\n" + end + "\n",
		begin + "\nDEK-Info : x\n" + body + "\n" + end + "\n", begin + "\nA: b\n" + end + "\n", begin + "\nA: b\n" + end + "\n" + private,
		begin + "\n" + private, begin + "\nxxxx\n" + begin + "\n" + body + "\n" + end + "\n", "-----BEGIN PRIVATE KEY\n" + body + "\n" + end + "\n",
		"-----BEGIN -----\n" + body + "\n-----END -----\n" + private, end + "\n" + private, "\n" + end + "\n" + private, begin, end, begin + "\n", "\n" + end,
		"-----BEGIN PRIVATE KEY----- \n" + body + "\n" + end + "\n", private + begin, private[:60], begin + "\n" + body + "\n" + end,
	}
	pool := slices.Clone(texts[2:])
	for _, der := range slices.Concat(privates[:6], publics[:3]) {
		pool = append(pool, pemOf("PRIVATE KEY", der)+pemOf("PUBLIC KEY", der))
	}
	for range 2500 {
		texts = append(texts, strings.ToValidUTF8(string(x.mutated([]byte(pool[x.rnd.Intn(len(pool))]))), "é"))
	}
	for _, text := range texts {
		x.call(privatePEM, text)
		x.call(publicPEM, text)
	}
}

func (x *cryptoExport) signing(keys map[int64][][]byte) {
	const sign, valid = "signatures/host.sign", "signatures/host.valid?"
	exact := map[int64]bool{0: true, 7: true, 8: true, 9: true}
	for scheme := range int64(13) {
		kind := stdhttp.SigSchemeKind(scheme)
		for i, der := range keys[kind] {
			key := rt.Bytes(der)
			public := []byte(stdhttp.SigPublicOf(key))
			for _, message := range [][]byte{nil, []byte("hello"), x.bytes(1000)} {
				signed := callCrypto(x.funcs[sign], []string{hexOf(der), fmt.Sprint(scheme), hexOf(message)})
				if exact[scheme] || signed[0] != "ok" {
					signed = x.call(sign, der, scheme, message)
				}
				if signed[0] != "ok" {
					x.call(valid, public, scheme, message, x.bytes(64))
					continue
				}
				signature := cryptoArgs(signed).bytes(1)
				x.call(valid, public, scheme, message, signature)
				x.call(valid, public, scheme, append([]byte{1}, message...), signature)
				x.call(valid, public, scheme, message, append([]byte{0}, signature...))
				x.call(valid, public, scheme, message, append(slices.Clone(signature), 0))
				x.call(valid, public, scheme, message, signature[1:])
				for range 8 {
					x.call(valid, public, scheme, message, x.mutated(signature))
				}
				x.call(valid, public, (scheme+1)%13, message, signature)
				x.call(valid, public, (scheme+3)%13, message, signature)
				if i == 0 {
					x.oddSignatures(public, scheme, message, signature)
				}
			}
		}
		for other := range int64(5) {
			if other != kind {
				x.call(sign, keys[other][0], scheme, "hello")
			}
		}
	}
	// PSS takes a salt of any length.
	k, err := x509.ParsePKCS8PrivateKey([]byte(sigRSA))
	if err != nil {
		x.t.Fatal(err)
	}
	for _, salt := range []int{1, 20, 32, 100, rsa.PSSSaltLengthAuto} {
		message := []byte("salted")
		digest := sha256.Sum256(message)
		signature, err := rsa.SignPSS(cryptorand.Reader, k.(*rsa.PrivateKey), crypto.SHA256, digest[:], &rsa.PSSOptions{SaltLength: salt})
		if err != nil {
			x.t.Fatal(err)
		}
		x.call(valid, sigRSAPub, 10, message, signature)
	}
	// Ed25519 public keys of low order and past the field's prime, and a
	// signature whose scalar is past the group's order.
	order, _ := new(big.Int).SetString("7237005577332262213973186563042994240857116359379907606001950938285454250989", 10)
	for _, point := range []string{
		"0100000000000000000000000000000000000000000000000000000000000000",
		"0000000000000000000000000000000000000000000000000000000000000000",
		"0000000000000000000000000000000000000000000000000000000000000080",
		"0100000000000000000000000000000000000000000000000000000000000080",
		"ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
		"edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
		"eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
		"eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
		"26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05",
		"c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a",
		"0200000000000000000000000000000000000000000000000000000000000000",
	} {
		public := stdhttp.SigEd25519PublicFromBytes(rt.Bytes(mustHex(point))).Ok
		for _, r := range []string{point, "0100000000000000000000000000000000000000000000000000000000000000", "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f"} {
			for _, message := range []string{"", "a", "b", "c", "d"} {
				x.call(valid, public, 0, message, append([]byte(mustHex(r)), make([]byte, 32)...))
			}
		}
	}
	signature := []byte(stdhttp.SigSign(rt.Bytes(sigEdPriv), 0, "hello"))
	s := slices.Clone(signature[32:])
	slices.Reverse(s)
	n := new(big.Int).SetBytes(s)
	s = n.Add(n, order).FillBytes(make([]byte, 32))
	slices.Reverse(s)
	x.call(valid, sigEdPub, 0, "hello", append(slices.Clone(signature[:32]), s...))
}

// oddSignatures checks ECDSA signatures whose numbers are out of range or
// written in another way.
func (x *cryptoExport) oddSignatures(public []byte, scheme int64, message, signature []byte) {
	const valid = "signatures/host.valid?"
	curve := map[int64]int{1: 0, 2: 0, 3: 1, 4: 1, 5: 2, 6: 2}
	at, ok := curve[scheme]
	if !ok {
		return
	}
	n := new(big.Int).SetBytes([]byte(mustHex(orders[at])))
	size := len(mustHex(orders[at]))
	var r, s *big.Int
	if scheme%2 == 1 {
		r, s = new(big.Int).SetBytes(signature[:size]), new(big.Int).SetBytes(signature[size:])
	} else {
		var pair struct{ R, S *big.Int }
		if _, err := asn1.Unmarshal(signature, &pair); err != nil {
			x.t.Fatal(err)
		}
		r, s = pair.R, pair.S
	}
	minus := func(v *big.Int) *big.Int { return new(big.Int).Sub(n, v) }
	plus := func(v *big.Int) *big.Int { return new(big.Int).Add(n, v) }
	zero, one := big.NewInt(0), big.NewInt(1)
	for _, pair := range [][2]*big.Int{{r, minus(s)}, {zero, s}, {r, zero}, {zero, zero}, {n, s}, {r, n}, {plus(r), s}, {r, plus(s)}, {s, r}, {one, one}, {new(big.Int).Neg(r), s}} {
		if scheme%2 == 0 {
			x.call(valid, public, scheme, message, x.der([]*big.Int{pair[0], pair[1]}))
		} else if pair[0].Sign() >= 0 && pair[0].BitLen() <= 8*size && pair[1].BitLen() <= 8*size {
			x.call(valid, public, scheme, message, append(pair[0].FillBytes(make([]byte, size)), pair[1].FillBytes(make([]byte, size))...))
		}
	}
	if scheme%2 == 0 {
		number := func(v *big.Int, zeros int) []byte {
			return x.der(asn1.RawValue{Tag: 2, Bytes: append(make([]byte, zeros), v.Bytes()...)})
		}
		pair := func(parts ...[]byte) []byte {
			return x.der(asn1.RawValue{Tag: 16, IsCompound: true, Bytes: slices.Concat(parts...)})
		}
		x.call(valid, public, scheme, message, pair(number(r, 3), number(s, 0)))
		x.call(valid, public, scheme, message, pair(number(r, 0), number(s, 2)))
		x.call(valid, public, scheme, message, pair(number(r, 1), number(s, 1), number(one, 0)))
		long := pair(x.der(r), x.der(s))
		if long[1] < 0x80 {
			x.call(valid, public, scheme, message, append([]byte{0x30, 0x81}, long[1:]...))
		}
		x.call(valid, public, scheme, message, append([]byte{0x30, 0x80}, append(long[2:], 0, 0)...))
	}
}

func (x *cryptoExport) encryption(keys, small []*testRSA) {
	const encrypt, decrypt = "signatures/host.encrypt", "signatures/host.decrypt"
	null := asn1.NullRawValue
	pairs := func(keys []*testRSA) (ders [][2][]byte) {
		for _, k := range keys {
			private := stdhttp.SigPrivateFromDER(rt.Bytes(x.der(*k))).Ok
			ders = append(ders, [2][]byte{[]byte(private), []byte(stdhttp.SigPublicOf(private))})
		}
		return ders
	}
	for _, key := range pairs(keys) {
		for encryption := range 3 {
			for _, n := range []int{0, 1, 30, 62, 63, 94, 95, 190, 191, 600} {
				plain, label := x.bytes(n), x.bytes(x.rnd.Intn(2)*7)
				want := callCrypto(x.funcs[encrypt], []string{hexOf(key[1]), fmt.Sprint(encryption), hexOf(plain), hexOf(label)})
				if want[0] != "ok" {
					x.call(encrypt, key[1], encryption, plain, label)
					x.call(decrypt, key[0], encryption, x.bytes(n), label)
					continue
				}
				sealed := cryptoArgs(want).bytes(1)
				x.call(decrypt, key[0], encryption, sealed, label)
				x.call(decrypt, key[0], encryption, sealed, append(label, 1))
				x.call(decrypt, key[0], (encryption+1)%3, sealed, label)
				x.call(decrypt, key[0], encryption, x.mutated(sealed), label)
				x.call(decrypt, key[0], encryption, append([]byte{0}, sealed...), label)
			}
			// One that starts with a zero is read without it too.
			for {
				want := callCrypto(x.funcs[encrypt], []string{hexOf(key[1]), fmt.Sprint(encryption), "", ""})
				if want[0] != "ok" {
					break
				}
				if sealed := cryptoArgs(want).bytes(1); sealed[0] == 0 {
					x.call(decrypt, key[0], encryption, sealed[1:], "")
					break
				}
			}
			x.call(decrypt, key[0], encryption, "", "")
			x.call(decrypt, key[0], encryption, bytes.Repeat([]byte{0xff}, 128), "")
		}
	}
	for _, key := range pairs(small) {
		for encryption := range 3 {
			x.call(encrypt, key[1], encryption, "", "")
			x.call(encrypt, key[1], encryption, "a", "")
			x.call(decrypt, key[0], encryption, x.bytes(64), "")
		}
	}
	// Go checks an exponent when the key is used, not when it is read.
	for _, e := range []int64{1, 2, 4, 1 << 31, 1<<31 + 1} {
		public := x.der(testPKIX{testAlgorithm{oidRSA, null}, asn1.BitString{Bytes: x.der(testRSAPublic{keys[0].N, big.NewInt(e)}), BitLength: 8 * len(x.der(testRSAPublic{keys[0].N, big.NewInt(e)}))}})
		x.call(encrypt, public, 0, "a", "")
		x.call("signatures/host.valid?", public, 7, "a", x.bytes(256))
	}
	x.call(encrypt, sigRSAPub, 3, "a", "")
	x.call(encrypt, sigRSAPub, -1, "a", "")
	x.call(decrypt, sigRSA, 3, "a", "")
	x.call(decrypt, sigRSA, 0, sigRSAOAEP, "nomi")
}

func (x *cryptoExport) compress() {
	const encode, decode, header = "compress/host.encode", "compress/host.decode", "compress/host.gzip_header"
	const decodeAt, reader = "compress/host.decode_at", "compress/host.reader"
	const most = 1 << 40
	var streams []struct {
		format int
		data   []byte
		dict   any
	}
	add := func(format int, data []byte, dict any) {
		streams = append(streams, struct {
			format int
			data   []byte
			dict   any
		}{format, data, dict})
	}
	names := []string{"", "notes.txt", "é ÿ", "日本", "a\x00b", strings.Repeat("n", 600)}
	for format := range 3 {
		for level := -1; level < 11; level++ {
			sizes := []int{0, 1, 100, 5000}
			if level%3 == 0 {
				sizes = append(sizes, 70000)
			}
			for _, n := range sizes {
				var dict any
				if level%3 == 1 {
					dict = x.words([]int{0, 10, 3000, 40000}[x.rnd.Intn(4)])
				}
				name, comment := names[x.rnd.Intn(5)], names[x.rnd.Intn(5)]
				modified := []int64{0, -5, 1, 1_700_000_000, 1<<32 - 1, 1 << 32}[x.rnd.Intn(6)]
				os := []int64{255, 0, 3, 254, -1, 256}[x.rnd.Intn(6)]
				data := x.words(n)
				if n == 5000 {
					data = x.bytes(n)
				}
				made := x.made(x.call(encode, format, data, level, name, comment, modified, os, dict))
				if format == 0 {
					dict = nil
				}
				add(format, made, dict)
			}
		}
	}
	huge := new(big.Int).Lsh(big.NewInt(1), 90)
	x.call(encode, 0, "a", 3, "", "", huge, huge, nil)
	x.call(encode, 7, "a", 100, names[5], "", 0, 255, nil)
	add(0, x.made(x.call(encode, 0, "a", 3, names[5], "", 0, 255, nil)), nil)
	add(0, slices.Concat(streams[1].data, streams[2].data, streams[7].data), nil)
	add(0, append(slices.Clone(streams[2].data), "trailing"...), nil)
	add(0, append(slices.Clone(streams[2].data), 0, 0, 0), nil)
	// The parts of a gzip header no writer here writes.
	member := streams[1].data
	for _, h := range [][]byte{
		{0x1f, 0x8b, 8, 4, 0, 0, 0, 0, 0, 3, 5, 0, 1, 2, 3, 4, 5}, {0x1f, 0x8b, 8, 2, 0, 0, 0, 0, 0, 3, 0, 0}, {0x1f, 0x8b, 8, 1, 0, 0, 0, 0, 0, 3},
		{0x1f, 0x8b, 8, 0xe0, 0, 0, 0, 0, 0, 3}, {0x1f, 0x8b, 7, 0, 0, 0, 0, 0, 0, 3}, {0x1f, 0x8b, 8, 28, 1, 0, 0, 0, 0, 3, 1, 0, 9, 'n', 0, 'c', 0},
		{0x1f, 0x8b, 8, 30, 1, 0, 0, 0, 0, 3, 1, 0, 9, 'n', 0, 'c', 0, 0x4c, 0x1b},
	} {
		add(0, append(h, member[10:]...), nil)
	}
	// Raw deflate blocks of each kind, well and badly made.
	for _, block := range []string{
		"010000ffff", "010000fffe", "010100feff61", "010100feff", "000000ffff010000ffff", "030000", "4b0400", "0300", "07", "05", "ff",
		"0580", "05c0810801000000000020", "4b4c4a4e494d4bcf00", "630000", "6300", "4b04004b0400", "00", "0000", "000500", "04c0",
	} {
		add(2, []byte(mustHex(block)), nil)
		add(1, append([]byte{0x78, 0x9c}, mustHex(block)...), nil)
	}
	for _, s := range streams {
		x.call(decode, s.format, s.data, int64(most), s.dict)
		x.call(decode, s.format, s.data, int64(most), []byte("another"))
		x.call(decode, (s.format+1)%3, s.data, int64(most), nil)
		x.call(decode, (s.format+2)%3, s.data, int64(most), nil)
		x.call(header, s.data, 0)
		out := callCrypto(x.funcs[decode], []string{fmt.Sprint(s.format), hexOf(s.data), fmt.Sprint(most), dictOf(s.dict)})
		size := 0
		if out[0] == "ok" {
			size = len(out[1]) / 2
		}
		for _, limit := range []int{-1, 0, size - 1, size, size + 1} {
			x.call(decode, s.format, s.data, limit, s.dict)
		}
		before, after := x.rnd.Intn(20), x.rnd.Intn(20)
		padded := slices.Concat(x.bytes(before), s.data, x.bytes(after))
		x.call(decodeAt, s.format, padded, before, int64(most), s.dict)
		x.call(decodeAt, s.format, padded, before, size, s.dict)
		x.call(decodeAt, s.format, padded, before, size-1, s.dict)
		x.call(decodeAt, s.format, s.data, len(s.data), int64(most), s.dict)
		if len(s.data) > 6000 {
			for _, chunk := range []int{1000, 4096, 9000, 1 << 20} {
				x.call(reader, s.format, s.data, chunk, s.dict, -1)
			}
			x.call(reader, s.format, s.data, 3000, s.dict, x.rnd.Intn(4))
			x.call(decode, s.format, x.mutated(s.data), int64(most), s.dict)
			x.call(decode, s.format, s.data[:x.rnd.Intn(len(s.data))], int64(most), s.dict)
			continue
		}
		for _, chunk := range []int{1, 7, 100, 5000} {
			x.call(reader, s.format, s.data, chunk, s.dict, -1)
		}
		x.call(reader, s.format, s.data, 5, s.dict, x.rnd.Intn(6))
		for range 25 {
			changed := x.mutated(s.data)
			x.call(decode, s.format, changed, int64(most), s.dict)
			x.call(decodeAt, s.format, changed, 0, int64(most), s.dict)
			x.call(reader, s.format, changed, 1+x.rnd.Intn(60), s.dict, -1)
			if s.format == 0 {
				x.call(header, changed, 0)
			}
		}
	}
	for _, offset := range []any{-1, 1, 5000, huge} {
		x.call(header, member, offset)
		x.call(decodeAt, 0, member, offset, 10, nil)
	}
}

func dictOf(dict any) string {
	if d, ok := dict.([]byte); ok {
		return hexOf(d)
	}
	return "none"
}

func (x *cryptoExport) multipart() {
	const parse = "http/host.parse_multipart"
	const plain = `multipart/form-data; boundary=b`
	part := func(headers, content string) string { return "--b\r\n" + headers + "\r\n\r\n" + content + "\r\n" }
	field := func(name, value string) string {
		return part(`Content-Disposition: form-data; name="`+name+`"`, value)
	}
	quoted := func(content string) string {
		return part("Content-Disposition: form-data; name=q\r\nContent-Transfer-Encoding: Quoted-Printable", content)
	}
	bodies := []string{
		"", "--b--", "--b--\r\n", "--b", "--b\r\n", "--b\n", "preamble\r\n--b--", field("a", "1") + "--b--", field("a", "1") + "--b--\r\nepilogue",
		field("a", "1") + field("b", "") + field("a", "2") + "--b--\r\n", field("a", "1"), field("a", "1") + "--b",
		"pre\r\n\r\n" + field("a", "1") + "--b-- \t\r\n", strings.ReplaceAll(field("a", "1")+field("b", "2")+"--b--", "\r\n", "\n"),
		part("Content-Disposition: form-data; name=f; filename=\"dir/a \\\"b\\\".txt\"\r\nContent-Type: text/plain\r\nX-One: 1\r\nx-one: 2", "file") + field("z", "1") + "--b--",
		part("Content-Disposition: form-data; name=f; filename=\"\"", "x") + "--b--", part("Content-Disposition: form-data; name=f; filename=/", "x") + "--b--",
		part("Content-Disposition: form-data; name=f; filename=\"C:\\dir\\a.txt\"", "") + "--b--", part("Content-Disposition: form-data; name=f; filename=\"a/b//\"", "") + "--b--",
		part("Content-Disposition: form-data; name*=utf-8''%e2%82%ac; filename*0=\"a\"; filename*1*=%20b", "x") + "--b--",
		part("Content-Disposition: form-data; name*=latin1''%e2; name=\"plain\"", "x") + "--b--", part("Content-Disposition: attachment; name=a", "x") + "--b--",
		part("Content-Disposition: form-data; name=a; name=b", "x") + "--b--", part("Content-Disposition: form-data; name=a; name=a;", "x") + "--b--",
		part("X: y", "x") + field("a", "1") + "--b--", part("Content-Disposition: form-data;\r\n name=folded", "x") + "--b--",
		part(" X: y", "x") + "--b--", part("no colon", "x") + "--b--", part("Bad\x01: y", "x") + "--b--", part("X y : z\r\nContent-Disposition: form-data; name=s", "x") + "--b--",
		part("X: \x01", "x") + "--b--", part(": x", "x") + "--b--", "--b\r\nContent-Disposition: form-data; name=a", "--b\r\nContent-Disposition: form-data; name=a\r\n\r\n",
		"--b\r\n\r\n--b--", "--b\r\nContent-Disposition: form-data; name=a\r\n\r\n--b--", "--b\r\nContent-Disposition: form-data; name=a\r\n\r\n--bx\r\n--b--",
		field("a", "x\r\n--bx\r\n--b-\r\ny") + "--b--", field("a", "x\r\n--b y") + "--b--", field("a", "x") + "\r\n--b--", field("a", "x") + "junk\r\n--b--",
		field("a", "x") + "\r\njunk\r\n--b--", field("a", "x\r\n--b") + "--b--", field("a", "x") + "--b--x\r\n", strings.Repeat("p", 5000) + "\r\n--b--", strings.Repeat("p", 4096) + "\n--b--",
		strings.Repeat("p", 4095) + "\n--b--", strings.Repeat("p", 4096), strings.Repeat("p", 4095),
		quoted("a=3Db=\r\nc  \r\nd=E2=82=AC") + "--b--", quoted("a=zz") + "--b--", quoted("a=") + "--b--", quoted("=") + "--b--", quoted("a= x") + "--b--", quoted("a=\tb\r\n") + "--b--",
		quoted("a=4") + "--b--", quoted("a\x01") + "--b--", quoted("a\xff =3d\n\n=") + "--b--", quoted(strings.Repeat("q", 5000)) + "--b--", quoted("ab=") + "--c", quoted("ab"),
		quoted(strings.Repeat("q", 4096)) + "--b--", quoted(strings.Repeat("q", 4095)+"\n") + "--b--",
		strings.Repeat(field("a", "1"), 1000) + "--b--", strings.Repeat(field("a", "1"), 1001) + "--b--", strings.Repeat(part("X: y", ""), 1001) + "--b--",
		part("Content-Disposition: form-data; name=h\r\n"+strings.Repeat("X: y\r\n", 9998)+"X: y", "x") + "--b--",
		part("Content-Disposition: form-data; name=h\r\n"+strings.Repeat("X: y\r\n", 9999)+"X: y", "x") + "--b--",
		part("Content-Disposition: form-data; name=h; filename=f\r\n"+strings.Repeat("X: y\r\n", 6000)+"X: y", "x") + part("Content-Disposition: form-data; name=i\r\n"+strings.Repeat("X: y\r\n", 6000)+"X: y", "x") + "--b--",
		"--b\r\n " + strings.Repeat("s", 79) + "\r\n", "--b\r\n " + strings.Repeat("s", 80) + "\r\n", field("a", strings.Repeat("v", 9000)) + "--b--",
	}
	for _, body := range bodies {
		x.call(parse, plain, body)
		for range 30 {
			if len(body) < 2000 {
				x.call(parse, plain, x.mutated([]byte(body)))
			}
		}
	}
	good := field("a", "1") + "--b--"
	types := []string{
		"", "multipart/form-data", "multipart/form-data; boundary=", `multipart/form-data; boundary=""`, "multipart/form-data;boundary=b", " Multipart/FORM-data ; Boundary=b ; ",
		"multipart/form-data; boundary=\"b\"", "multipart/form-data; boundary=\"b", "multipart/form-data; boundary=b; boundary=b", "multipart/form-data; boundary=b; boundary=c",
		"multipart/form-data; boundary=b; x", "multipart/form-data; boundary=b;;", "multipart/form-data; boundary=b; x=1 y", "multipart/mixed; boundary=b", "text/plain", "form-data", "multipart/", "/form-data",
		"multipart/form-data boundary=b", "multipart/form-data; boundary*=utf-8''b", "multipart/form-data; boundary*=UTF-8'en'%62", "multipart/form-data; boundary*=us-ascii''%6", "multipart/form-data; boundary*=x''b",
		"multipart/form-data; boundary*0=\"\"; boundary*1=b", "multipart/form-data; boundary*1=b", "multipart/form-data; boundary*0*=utf-8''%62; boundary*2=c", "multipart/form-data; boundary*=b", "multipart/form-data; boundary*0*=b",
		"multipart/form-data\u00a0; boundary=b", "multipart/form-data;\u2003boundary\u00a0=\u3000b", "mult\u0130part/form-data; boundary=b", "multipart/form-data; boundary=\u212a", "multipart/form-data; boundary=\"\\b\"",
		"multipart/form-data; boundary=\"\\\"\"", "multipart/form-data; boundary=\"a b\"", "multipart/form-data; boundary=b\r\n", "multipart/form-data; boundary=\"b\nc\"", "multipart/form-data; =b", "multipart/form-data; boundary=b, c",
	}
	for _, kind := range types {
		x.call(parse, kind, good)
		x.call(parse, kind, "--\r\n")
		x.call(parse, kind, strings.ReplaceAll(good, "--b", "--\""))
		x.call(parse, kind, strings.ReplaceAll(good, "--b", "--a b"))
		for range 12 {
			x.call(parse, strings.ToValidUTF8(string(x.mutated([]byte(kind))), "é"), good)
		}
	}
}
