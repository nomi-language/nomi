package stdlibadapters

import (
	"encoding/hex"
	"strings"

	"github.com/nomi-language/nomi/internal/stdhash"
	"github.com/nomi-language/nomi/internal/stdhttp"
	"github.com/nomi-language/nomi/rt"
)

// The keys the std::signatures::host cases run over: RFC 8032's first Ed25519
// key, a P-256 key from a fixed scalar, and keys that do not parse. A
// freshly generated key, an ECDSA or PSS signature and an RSA key are
// random, so their rows are recorded by shape.
var (
	sigEdSeed = mustHex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
	sigEdPriv = string(stdhttp.SigEd25519FromSeed(rt.Bytes(sigEdSeed)).Ok)
	sigEdPub  = string(stdhttp.SigPublicOf(rt.Bytes(sigEdPriv)))
	// RFC 7515, appendix A.3's P-256 key.
	sigP256 = string(stdhttp.SigPrivateFromPEM("-----BEGIN PRIVATE KEY-----\n" +
		"MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgjpsQnnGQmL+YBIff\n" +
		"H1136cspYG6+0iY7X1fCE9+E9LKhRANCAAR/zc4ncPbEXUGDy+5v20t7WAczNXvp\n" +
		"7xO6z248e9FURcfxRM0bvZt+hyzf7bnuufSzaV1uqQskrYpGIyiFiOWt\n" +
		"-----END PRIVATE KEY-----\n").Ok)
	sigP256Pub = string(stdhttp.SigPublicOf(rt.Bytes(sigP256)))
)

// RFC 5869, appendix A.1's input keying material, salt and info.
var (
	hkdfSecret = mustHex("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b")
	hkdfSalt   = mustHex("000102030405060708090a0b0c")
	hkdfInfo   = mustHex("f0f1f2f3f4f5f6f7f8f9")
)

func mustHex(s string) string {
	b, err := hex.DecodeString(s)
	if err != nil {
		panic(err)
	}
	return string(b)
}

func cryptoCases() map[string][]hostCase {
	edPEM := string(stdhttp.SigPrivateToPEM(rt.Bytes(sigEdPriv)))
	edPubPEM := string(stdhttp.SigPublicToPEM(rt.Bytes(sigEdPub)))
	message := hBytes("hello")
	edSig := string(stdhttp.SigSign(rt.Bytes(sigEdPriv), 0, rt.Bytes("hello")))
	// std/hash's digests: each algorithm's code over a few inputs, and a
	// Hasher of each, plain and HMAC, part way through one.
	blobs := []any{hBytes(""), hBytes("abc"), hBytes("\x00\xff"), hBytes(strings.Repeat("0123456789", 30))}
	var digests, macs, fresh, keyed, updates, hashers []hostCase
	var started []any
	for code := range int64(13) {
		fresh = append(fresh, hostCase{args: args(hInt(code))})
		for _, b := range blobs {
			digests = append(digests, hostCase{args: args(hInt(code), b)})
		}
		for _, k := range []any{hBytes(""), hBytes("key"), hBytes(strings.Repeat("k", 200))} {
			keyed = append(keyed, hostCase{args: args(hInt(code), k)})
			macs = append(macs, hostCase{args: args(hInt(code), k, hBytes("The quick brown fox"))})
		}
		h := stdhash.HasherUpdate(stdhash.HasherNew(code), "ab")
		started = append(started, h, stdhash.HasherUpdate(stdhash.HasherNewHMAC(code, "key"), "ab"))
	}
	for _, h := range started {
		hashers = append(hashers, hostCase{args: args(h)})
		for _, b := range blobs[:3] {
			updates = append(updates, hostCase{args: args(h, b)})
		}
	}
	var shakes []hostCase
	for _, b := range blobs[:3] {
		for _, n := range []any{hInt(0), hInt(1), hInt(32), hInt(200)} {
			shakes = append(shakes, hostCase{args: args(b, n)})
		}
	}
	shakes = append(shakes, hostCase{args: args(hBytes(""), hBig("18446744073709551616"))})
	return map[string][]hostCase{
		"hash.digest_by":       digests,
		"hash.hmac_by":         macs,
		"hash.hasher_new":      fresh,
		"hash.hasher_new_hmac": keyed,
		"hash.Hasher.update":   updates,
		"hash.Hasher.finish":   hashers,
		"hash.shake128":        shakes,
		"hash.shake256":        shakes,
		"hash.pbkdf2_sha256": cases(
			args(hBytes("passwd"), hBytes("salt"), hInt(1), hInt(64)),
			args(hBytes(""), hBytes(""), hInt(2), hInt(16)),
			args(hBytes("p"), hBytes("s"), hInt(1), hInt(33)),
		),
		// RFC 5869, appendix A.1's inputs over SHA-256, SHA-512, SHA3-256
		// and BLAKE2s, the limit's edge, and a length past int64.
		"hash.hkdf_by": cases(
			args(hInt(0), hBytes(hkdfSecret), hBytes(hkdfSalt), hBytes(hkdfInfo), hInt(42)),
			args(hInt(1), hBytes(hkdfSecret), hBytes(hkdfSalt), hBytes(hkdfInfo), hInt(42)),
			args(hInt(7), hBytes(hkdfSecret), hBytes(hkdfSalt), hBytes(hkdfInfo), hInt(42)),
			args(hInt(12), hBytes(hkdfSecret), hBytes(hkdfSalt), hBytes(hkdfInfo), hInt(42)),
			args(hInt(0), hBytes(""), hBytes(""), hBytes(""), hInt(8160)),
			args(hInt(0), hBytes("s"), hBytes(""), hBytes(""), hInt(8161)),
			args(hInt(1), hBytes("s"), hBytes(""), hBytes(""), hInt(16321)),
			args(hInt(0), hBytes("s"), hBytes(""), hBytes(""), hBig("100000000000000000000000")),
		),
		"hash.hkdf_extract_by": cases(
			args(hInt(0), hBytes(hkdfSecret), hBytes(hkdfSalt)),
			args(hInt(1), hBytes(hkdfSecret), hBytes(hkdfSalt)),
			args(hInt(2), hBytes(""), hBytes("")),
			args(hInt(11), hBytes(""), hBytes("")),
		),
		"hash.hkdf_expand_by": cases(
			args(hInt(0), hBytes(mustHex("077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5")), hBytes(hkdfInfo), hInt(42)),
			args(hInt(1), hBytes(strings.Repeat("k", 64)), hBytes(hkdfInfo), hInt(100)),
			args(hInt(0), hBytes("k"), hBytes(""), hInt(8161)),
			args(hInt(1), hBytes("k"), hBytes(""), hInt(16321)),
		),
		"signatures/host.generate_ed25519": {{args: args(), shapeOnly: true}},
		"signatures/host.generate_ecdsa": {
			{args: args(hInt(1)), shapeOnly: true},
			{args: args(hInt(2)), shapeOnly: true},
			{args: args(hInt(3)), shapeOnly: true},
		},
		"signatures/host.scheme_name": unary(hInt(0), hInt(1), hInt(6), hInt(12)),
		"signatures/host.scheme_kind": unary(hInt(0), hInt(1), hInt(2), hInt(3), hInt(4), hInt(5), hInt(6), hInt(7), hInt(8), hInt(9), hInt(10), hInt(11), hInt(12)),
		"signatures/host.generate_rsa": {
			{args: args(hInt(1024))},
			{args: args(hInt(8193))},
			{args: args(hInt(2048)), shapeOnly: true},
		},
		"signatures/host.private_from_der": unary(hBytes(sigEdPriv), hBytes(sigP256), hBytes("not a key"), hBytes("")),
		"signatures/host.private_from_pem": unary(hStr(edPEM), hStr(edPubPEM), hStr("hello"),
			hStr("-----BEGIN ENCRYPTED PRIVATE KEY-----\nAAAA\n-----END ENCRYPTED PRIVATE KEY-----\n"),
			hStr("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n")),
		"signatures/host.private_to_pem":    unary(hBytes(sigEdPriv), hBytes(sigP256)),
		"signatures/host.private_kind":      unary(hBytes(sigEdPriv), hBytes(sigP256), hBytes("junk")),
		"signatures/host.public_of":         unary(hBytes(sigEdPriv), hBytes(sigP256), hBytes("junk")),
		"signatures/host.public_from_der":   unary(hBytes(sigEdPub), hBytes(sigP256Pub), hBytes(sigEdPriv), hBytes("")),
		"signatures/host.public_from_pem":   unary(hStr(edPubPEM), hStr(edPEM), hStr("")),
		"signatures/host.public_to_pem":     unary(hBytes(sigEdPub), hBytes(sigP256Pub)),
		"signatures/host.public_kind":       unary(hBytes(sigEdPub), hBytes(sigP256Pub), hBytes("junk")),
		"signatures/host.ed25519_from_seed": unary(hBytes(sigEdSeed), hBytes(sigEdSeed[:31]), hBytes("")),
		"signatures/host.ed25519_seed":      unary(hBytes(sigEdPriv), hBytes(sigP256)),
		"signatures/host.ed25519_public_from_bytes": unary(
			hBytes(mustHex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")), hBytes("short")),
		"signatures/host.ed25519_public_bytes": unary(hBytes(sigEdPub), hBytes(sigP256Pub)),
		"signatures/host.sign": {
			{args: args(hBytes(sigEdPriv), hInt(0), message)},
			{args: args(hBytes(sigEdPriv), hInt(1), message)},
			{args: args(hBytes(sigP256), hInt(1), message), shapeOnly: true},
			{args: args(hBytes(sigP256), hInt(2), message), shapeOnly: true},
			{args: args(hBytes(sigP256), hInt(3), message)},
			{args: args(hBytes(sigEdPriv), hInt(10), message)},
			{args: args(hBytes("junk"), hInt(0), message)},
		},
		"signatures/host.is_valid": cases(
			args(hBytes(sigEdPub), hInt(0), message, hBytes(edSig)),
			args(hBytes(sigEdPub), hInt(0), hBytes("hellO"), hBytes(edSig)),
			args(hBytes(sigEdPub), hInt(1), message, hBytes(edSig)),
			args(hBytes(sigP256Pub), hInt(1), message, hBytes(strings.Repeat("\x00", 64))),
			args(hBytes(sigP256Pub), hInt(2), message, hBytes("")),
			args(hBytes(sigP256Pub), hInt(3), message, hBytes(strings.Repeat("\x00", 96))),
			args(hBytes("junk"), hInt(0), message, hBytes(edSig)),
		),
	}
}
