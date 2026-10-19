package rt

// Uuid is `std/uuid.Uuid`: a UUID's 128 bits as two 64-bit halves, the
// most significant first.
//
// Here for Seed's and Locale's reason (see rt/random.go): nothing in rt
// operates on it. std/uuid is written in Nomi, and a Go type in rt is what
// lets a std signature name the type across generated packages.
type Uuid struct {
	High int64
	Low  int64
}

// UuidError is `std/uuid.UuidError`: why text or bytes are not a UUID.
//
// Here for LocaleError's reason. Separator and Digit both carry an index and
// the character found, so they share the two slots:
//
//	Length    {length: Int}                one int64
//	Separator {index: Int, found: String}  Index, Found
//	Digit     {index: Int, found: String}  Index, Found
type UuidError struct {
	// Tag is 1..3 in std/uuid.nomi's declaration order. 0 means never
	// constructed.
	Tag uint8
	// Length is `Length`'s character or byte count.
	Length int64
	// Index is the position `Separator` and `Digit` name.
	Index int64
	// Found is the character `Separator` and `Digit` found there.
	Found string
}

// Tag values for UuidError, in std/uuid.nomi's declaration order.
const (
	TagUuidLength uint8 = iota + 1
	TagUuidSeparator
	TagUuidDigit
)
