package ast

// tupleOrdinals name a tuple's items in order: `t.first` reads item one,
// `t.second` item two (spec §4 *Tuples*). An item past the last has no name
// and is read by a pattern.
var tupleOrdinals = [...]string{
	"first", "second", "third", "fourth", "fifth",
	"sixth", "seventh", "eighth", "ninth", "tenth",
	"eleventh", "twelfth", "thirteenth", "fourteenth", "fifteenth",
	"sixteenth", "seventeenth", "eighteenth", "nineteenth", "twentieth",
}

// TupleOrdinalCount is how many items of a tuple have an ordinal name.
const TupleOrdinalCount = len(tupleOrdinals)

// TupleOrdinal is the name that reads the item at zero-based index i of a
// tuple: "first" for 0. ok is false past the last ordinal.
func TupleOrdinal(i int) (name string, ok bool) {
	if i < 0 || i >= len(tupleOrdinals) {
		return "", false
	}
	return tupleOrdinals[i], true
}

// TupleOrdinalIndex is the zero-based index the ordinal name reads: 0 for
// "first". ok is false for a name that is no ordinal.
func TupleOrdinalIndex(name string) (index int, ok bool) {
	for i, o := range tupleOrdinals {
		if o == name {
			return i, true
		}
	}
	return 0, false
}
