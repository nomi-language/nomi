package rt

import (
	"crypto/hmac"
	"crypto/sha512"
	"encoding/hex"
	"testing"
)

func mustUnhex(t *testing.T, s string) Bytes {
	t.Helper()
	b, err := hex.DecodeString(s)
	if err != nil {
		t.Fatal(err)
	}
	return Bytes(b)
}

// RFC 5869, appendix A.1 to A.3: HKDF-SHA256's pseudorandom key and output
// for a basic case, a case of long inputs and output, and one with no salt
// and no info. Each is also the expand of the extract.
func TestHKDFSHA256MatchesRFC5869(t *testing.T) {
	for _, c := range []struct {
		name                         string
		secret, salt, info, prk, okm string
	}{
		{"A.1", "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b", "000102030405060708090a0b0c", "f0f1f2f3f4f5f6f7f8f9",
			"077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5",
			"3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"},
		{"A.2",
			"000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f" +
				"303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f",
			"606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f" +
				"909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeaf",
			"b0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedf" +
				"e0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfeff",
			"06a6b88c5853361a06104c9ceb35b45cef760014904671014a193f40c15fc244",
			"b11e398dc80327a1c8e7f78c596a49344f012eda2d4efad8a050cc4c19afa97c59045a99cac7827271cb41c65e590e09" +
				"da3275600c2f09b8367793a9aca3db71cc30c58179ec3e87c14c01d5c1f3434f1d87"},
		{"A.3", "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b", "", "",
			"19ef24a32c717b167f33a91d6f648bdf96596776afdb6377ac434c1c293ccb04",
			"8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"},
	} {
		secret, salt, info := mustUnhex(t, c.secret), mustUnhex(t, c.salt), mustUnhex(t, c.info)
		length := SmallInt(int64(len(c.okm) / 2))
		if got := hex.EncodeToString([]byte(HKDFExtractSHA256(secret, salt))); got != c.prk {
			t.Errorf("%s: extract = %s, want %s", c.name, got, c.prk)
		}
		if got := HKDFSHA256(secret, salt, info, length); got.Tag != TagOk || hex.EncodeToString([]byte(got.Ok)) != c.okm {
			t.Errorf("%s: hkdf = %x %q, want %s", c.name, got.Ok, got.Err, c.okm)
		}
		if got := HKDFExpandSHA256(mustUnhex(t, c.prk), info, length); got.Tag != TagOk || hex.EncodeToString([]byte(got.Ok)) != c.okm {
			t.Errorf("%s: expand = %x %q, want %s", c.name, got.Ok, got.Err, c.okm)
		}
	}
}

// HKDF-SHA512 is RFC 5869 with HMAC-SHA512: the pseudorandom key is
// HMAC(salt, secret), and output block i is HMAC(prk, T(i-1) | info | i),
// computed here with crypto/hmac alone over two blocks.
func TestHKDFSHA512IsRFC5869OverHMACSHA512(t *testing.T) {
	secret, salt, info := Bytes("a shared secret"), Bytes("some salt"), Bytes("session key")
	mac := func(key, data []byte) []byte {
		m := hmac.New(sha512.New, key)
		m.Write(data)
		return m.Sum(nil)
	}
	prk := mac([]byte(salt), []byte(secret))
	t1 := mac(prk, append([]byte(info), 1))
	t2 := mac(prk, append(append(append([]byte{}, t1...), info...), 2))
	want := hex.EncodeToString(append(t1, t2[:36]...))

	if got := hex.EncodeToString([]byte(HKDFExtractSHA512(secret, salt))); got != hex.EncodeToString(prk) {
		t.Errorf("extract = %s, want %x", got, prk)
	}
	if got := HKDFSHA512(secret, salt, info, SmallInt(100)); got.Tag != TagOk || hex.EncodeToString([]byte(got.Ok)) != want {
		t.Errorf("hkdf = %x %q, want %s", got.Ok, got.Err, want)
	}
	if got := HKDFExpandSHA512(Bytes(prk), info, SmallInt(100)); got.Tag != TagOk || hex.EncodeToString([]byte(got.Ok)) != want {
		t.Errorf("expand = %x %q, want %s", got.Ok, got.Err, want)
	}
}

// A length past 255 blocks is an Err that names the limit, at the limit's
// edge and for a length past int64.
func TestHKDFRefusesALengthPastItsLimit(t *testing.T) {
	huge, ok := ParseIntValue("100000000000000000000000")
	if !ok {
		t.Fatal("not an Int")
	}
	for _, c := range []struct {
		got  Result[Bytes, string]
		want string
	}{
		{HKDFSHA256(Bytes("s"), "", "", SmallInt(8161)), "an HKDF-SHA256 key is at most 8160 bytes, got 8161"},
		{HKDFExpandSHA512(Bytes("s"), "", SmallInt(16321)), "an HKDF-SHA512 key is at most 16320 bytes, got 16321"},
		{HKDFSHA512(Bytes("s"), "", "", IntOf(huge)), "an HKDF-SHA512 key is at most 16320 bytes, got 100000000000000000000000"},
	} {
		if c.got.Tag != TagErr || c.got.Err != c.want {
			t.Errorf("got %v, want Err(%q)", c.got, c.want)
		}
	}
	if got := HKDFSHA256(Bytes("s"), "", "", SmallInt(8160)); got.Tag != TagOk || len(got.Ok) != 8160 {
		t.Errorf("a key of 8160 bytes: %v", got.Err)
	}
}
