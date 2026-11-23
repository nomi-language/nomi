package rt

import (
	"crypto/hkdf"
	"crypto/pbkdf2"
	"crypto/sha256"
	"crypto/sha512"
	"crypto/subtle"
	"fmt"
	"hash"
)

// std/hash's constant-time comparison, PBKDF2 and HKDF. Its digests, MACs and
// Hasher are internal/stdhash's, beside BLAKE2, which rt does not import.

// EqualInConstantTime is std/hash's `equal_in_constant_time`: whether a and
// b hold the same bytes, taking a time that depends on their lengths and
// not on where they first differ.
func EqualInConstantTime(a, b Bytes) bool {
	return subtle.ConstantTimeCompare([]byte(a), []byte(b)) == 1
}

// PBKDF2SHA256 is std/hash's `pbkdf2_sha256`: PBKDF2 with HMAC-SHA256
// (RFC 8018) over password and salt, iterations rounds, length bytes long.
// std declares both counts PositiveInts of any size, and any length is
// derived: RFC 8018's own limit, (2^32 - 1) blocks of 32 bytes, is past
// what memory holds, so Go's error for it is a backstop. A count past int64
// saturates: as many iterations never end either, and as long a key is past
// that limit.
func PBKDF2SHA256(password, salt Bytes, iterations, length Int) Bytes {
	key, err := pbkdf2.Key(sha256.New, string(password), []byte(salt), int(iterations.Saturated()), int(length.Saturated()))
	if err != nil {
		Trap("hash.pbkdf2_sha256: " + err.Error())
	}
	return Bytes(key)
}

// HKDFSHA256 is std/hash's `hkdf_sha256`: RFC 5869's HKDF with
// HMAC-SHA256 over secret, salt and info, length bytes long, or why that
// length is past HKDF's limit of 255 blocks, 8,160 bytes.
func HKDFSHA256(secret, salt, info Bytes, length Int) Result[Bytes, string] {
	return hkdfKey(sha256.New, "HKDF-SHA256", secret, salt, info, length)
}

// HKDFSHA512 is std/hash's `hkdf_sha512`: HKDFSHA256 with HMAC-SHA512,
// whose limit is 16,320 bytes.
func HKDFSHA512(secret, salt, info Bytes, length Int) Result[Bytes, string] {
	return hkdfKey(sha512.New, "HKDF-SHA512", secret, salt, info, length)
}

// HKDFExtractSHA256 is std/hash's `hkdf_extract_sha256`: HKDF's extract
// step with HMAC-SHA256, the 32-byte pseudorandom key of secret and salt.
func HKDFExtractSHA256(secret, salt Bytes) Bytes {
	return hkdfExtract(sha256.New, secret, salt)
}

// HKDFExtractSHA512 is std/hash's `hkdf_extract_sha512`: the 64-byte
// pseudorandom key of secret and salt.
func HKDFExtractSHA512(secret, salt Bytes) Bytes {
	return hkdfExtract(sha512.New, secret, salt)
}

// HKDFExpandSHA256 is std/hash's `hkdf_expand_sha256`: HKDF's expand step
// with HMAC-SHA256, length bytes from the pseudorandom key key and info,
// or why that length is past the limit.
func HKDFExpandSHA256(key, info Bytes, length Int) Result[Bytes, string] {
	return hkdfExpand(sha256.New, "HKDF-SHA256", key, info, length)
}

// HKDFExpandSHA512 is std/hash's `hkdf_expand_sha512`.
func HKDFExpandSHA512(key, info Bytes, length Int) Result[Bytes, string] {
	return hkdfExpand(sha512.New, "HKDF-SHA512", key, info, length)
}

// hkdfLength is length as the int crypto/hkdf takes, or why it is past
// 255 blocks of h's size. std declares length a PositiveInt of any size,
// and one past int64 is past the limit too.
func hkdfLength[H hash.Hash](h func() H, name string, length Int) (int, error) {
	most := 255 * h().Size()
	if n := length.Saturated(); n <= int64(most) {
		return int(n), nil
	}
	return 0, fmt.Errorf("an %s key is at most %d bytes, got %s", name, most, length)
}

func hkdfKey[H hash.Hash](h func() H, name string, secret, salt, info Bytes, length Int) Result[Bytes, string] {
	n, err := hkdfLength(h, name, length)
	if err != nil {
		return Err[Bytes](err.Error())
	}
	key, err := hkdf.Key(h, []byte(secret), []byte(salt), string(info), n)
	if err != nil {
		return Err[Bytes](err.Error())
	}
	return Ok[Bytes, string](Bytes(key))
}

func hkdfExtract[H hash.Hash](h func() H, secret, salt Bytes) Bytes {
	key, err := hkdf.Extract(h, []byte(secret), []byte(salt))
	if err != nil {
		Trap("hash.hkdf_extract: " + err.Error())
	}
	return Bytes(key)
}

func hkdfExpand[H hash.Hash](h func() H, name string, key, info Bytes, length Int) Result[Bytes, string] {
	n, err := hkdfLength(h, name, length)
	if err != nil {
		return Err[Bytes](err.Error())
	}
	out, err := hkdf.Expand(h, []byte(key), string(info), n)
	if err != nil {
		return Err[Bytes](err.Error())
	}
	return Ok[Bytes, string](Bytes(out))
}
