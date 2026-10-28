package rt

import (
	"crypto/sha256"
	"encoding/hex"
)

// BytesSHA256 is the SHA-256 digest of data, 32 bytes: std/bytes'
// `Bytes.sha256`.
func BytesSHA256(data Bytes) Bytes {
	sum := sha256.Sum256([]byte(data))
	return Bytes(sum[:])
}

// BytesSHA256Hex is the SHA-256 digest of data as 64 lowercase hexadecimal
// digits: std/bytes' `Bytes.sha256_hex`.
func BytesSHA256Hex(data Bytes) string {
	sum := sha256.Sum256([]byte(data))
	return hex.EncodeToString(sum[:])
}
