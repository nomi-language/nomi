package completion

// Kind is what an item names. The kinds are numbered as the Language
// Server Protocol numbers its CompletionItemKind, so the language server
// sends a Kind as it is.
type Kind int

const (
	KindText       Kind = 1
	KindMethod     Kind = 2
	KindFunction   Kind = 3
	KindField      Kind = 5
	KindVariable   Kind = 6
	KindClass      Kind = 7
	KindInterface  Kind = 8
	KindModule     Kind = 9
	KindProperty   Kind = 10
	KindValue      Kind = 12
	KindEnum       Kind = 13
	KindKeyword    Kind = 14
	KindSnippet    Kind = 15
	KindFile       Kind = 17
	KindFolder     Kind = 19
	KindEnumMember Kind = 20
	KindConstant   Kind = 21
	KindStruct     Kind = 22
)

// kindWords is each kind's word, as the tour's editors show it.
var kindWords = map[Kind]string{
	KindText:       "text",
	KindMethod:     "method",
	KindFunction:   "function",
	KindField:      "field",
	KindVariable:   "local",
	KindClass:      "type",
	KindInterface:  "interface",
	KindModule:     "module",
	KindProperty:   "property",
	KindValue:      "value",
	KindEnum:       "enum",
	KindKeyword:    "keyword",
	KindSnippet:    "snippet",
	KindFile:       "file",
	KindFolder:     "folder",
	KindEnumMember: "variant",
	KindConstant:   "constant",
	KindStruct:     "struct",
}

// Word is k as one short lowercase word: `function`, `variant`, `local`.
func (k Kind) Word() string { return kindWords[k] }
