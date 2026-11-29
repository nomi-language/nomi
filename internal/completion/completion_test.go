package completion

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	protocol "github.com/tliron/glsp/protocol_3_16"
)

// A symbol's kind is the protocol's item kind for it, as the language
// server sends a Kind as it is.
func TestSymbolKindToCompletionKind(t *testing.T) {
	tests := []struct {
		kind     analysis.SymbolKind
		expected protocol.CompletionItemKind
	}{
		{analysis.SymbolFunction, protocol.CompletionItemKindFunction},
		{analysis.SymbolStruct, protocol.CompletionItemKindStruct},
		{analysis.SymbolEnum, protocol.CompletionItemKindEnum},
		{analysis.SymbolEnumVariant, protocol.CompletionItemKindEnumMember},
		{analysis.SymbolInterface, protocol.CompletionItemKindInterface},
		{analysis.SymbolBinding, protocol.CompletionItemKindVariable},
		{analysis.SymbolParam, protocol.CompletionItemKindVariable},
		{analysis.SymbolModule, protocol.CompletionItemKindModule},
	}
	for _, tt := range tests {
		got := symbolKindToCompletionKind(tt.kind)
		if protocol.CompletionItemKind(got) != tt.expected {
			t.Errorf("kind %v: expected %v, got %v", tt.kind, tt.expected, got)
		}
	}
}


func TestMatchQuality(t *testing.T) {
	tests := []struct {
		prefix, name string
		want         int
		ok           bool
	}{
		{"", "anything", 1, true},
		{"trim", "trim", 0, true},
		{"tr", "trim", 1, true},
		{"TR", "trim", 2, true},
		{"ts", "to_string", 3, true},
		{"to_s", "to_string", 1, true},
		{"tstr", "to_string", 3, true},
		{"sw", "starts_with", 3, true},
		{"oA", "orApply", 3, true},
		{"tsg", "to_string", 4, true},
		{"x", "to_string", 0, false},
		{"gt", "to_string", 0, false},
	}
	for _, tt := range tests {
		got, ok := matchQuality(tt.prefix, tt.name)
		if ok != tt.ok || (ok && got != tt.want) {
			t.Errorf("matchQuality(%q, %q) = %d, %v; want %d, %v", tt.prefix, tt.name, got, ok, tt.want, tt.ok)
		}
	}
}


func TestWordBounds(t *testing.T) {
	tests := []struct {
		src         string // ‸ marks the cursor
		word, typed string
	}{
		{"x = fo‸o + 1", "foo", "fo"},
		{"x = is_empty‸", "is_empty", "is_empty"},
		{"x = emp‸ty?", "empty", "emp"},
		{"x = ‸", "", ""},
		{"io.pr‸", "pr", "pr"},
	}
	for _, tt := range tests {
		off := strings.Index(tt.src, cursorMark)
		content := tt.src[:off] + tt.src[off+len(cursorMark):]
		start, end := wordBounds(content, off)
		if content[start:end] != tt.word || content[start:off] != tt.typed {
			t.Errorf("wordBounds(%q) = %q typed %q; want %q typed %q", tt.src, content[start:end], content[start:off], tt.word, tt.typed)
		}
	}
}


