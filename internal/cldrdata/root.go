// Package cldrdata holds the locale data Nomi takes from CLDR, and reads it.
//
// The data is one blob, root.cldr, that internal/cldrgen writes from the
// pinned CLDR release vendored in internal/cldrgen/data. `go generate
// ./internal/cldrdata` rewrites it, and cldrgen's TestGeneratedRootIsCurrent
// fails while it is stale. The blob is the root data every locale shares:
// plural rules (cardinal and ordinal) and parent locales.
//
// # Where the blob lives
//
// Today it is compiled into the binaries with go:embed (Embedded). The
// locale design puts locale data in the program image instead, so a program
// carries only what it uses. That changes where the bytes come from and
// nothing else: Decode reads a blob from any source, and the std adapters
// ask for a *Root rather than reading tables of their own.
//
// # Format
//
// Text, one record per line, fields separated by tabs:
//
//	nomi-cldr	1                         format version
//	cldr	48.2                              CLDR release
//	parent	<tag>	<parent tag>             CLDR parentLocales ("und" is root)
//	plural-parent	<tag>	<parent tag>     parentLocales for the plurals component
//	nonlikely-script-parent	<tag>          a tag whose script is not the language's likely one has this parent
//	cardinal	<tag,tag,...>	<category> <rule>	...   cardinal rules, shared by the listed locales
//	ordinal	<tag,tag,...>	<category> <rule>	...    ordinal rules
//
// A rule set lists every category but `other`, which is what matches when
// no rule does.
package cldrdata

import (
	_ "embed"
	"fmt"
	"sort"
	"strings"
	"sync"
)

//go:generate go run ../cldrgen/gen

//go:embed root.cldr
var rootBlob []byte

// FormatVersion is the blob format this package reads.
const FormatVersion = "1"

// Root is the decoded root blob.
type Root struct {
	// Version is the CLDR release the blob was generated from.
	Version string
	// NonlikelyScriptParent is the parent of a language-script tag whose
	// script is not the language's likely script ("und": root).
	NonlikelyScriptParent string

	parents       map[string]string
	pluralParents map[string]string
	cardinal      map[string]*RuleSet
	ordinal       map[string]*RuleSet
}

// Embedded is the blob compiled into this binary, decoded once.
var Embedded = sync.OnceValue(func() *Root {
	r, err := Decode(rootBlob)
	if err != nil {
		panic("cldrdata: the embedded root blob does not decode: " + err.Error())
	}
	return r
})

// EmbeddedSize is the size in bytes of the blob compiled into this binary.
func EmbeddedSize() int { return len(rootBlob) }

// Decode reads a root blob.
func Decode(blob []byte) (*Root, error) {
	r := &Root{
		parents:       map[string]string{},
		pluralParents: map[string]string{},
		cardinal:      map[string]*RuleSet{},
		ordinal:       map[string]*RuleSet{},
	}
	lines := strings.Split(strings.TrimSuffix(string(blob), "\n"), "\n")
	if len(lines) == 0 || lines[0] != "nomi-cldr\t"+FormatVersion {
		return nil, fmt.Errorf("not a version %s root blob", FormatVersion)
	}
	for n, line := range lines[1:] {
		fields := strings.Split(line, "\t")
		bad := func(err string) error { return fmt.Errorf("root blob, line %d: %s", n+2, err) }
		switch fields[0] {
		case "cldr":
			if len(fields) != 2 {
				return nil, bad("cldr takes one field")
			}
			r.Version = fields[1]
		case "parent", "plural-parent":
			if len(fields) != 3 {
				return nil, bad(fields[0] + " takes two fields")
			}
			table := r.parents
			if fields[0] == "plural-parent" {
				table = r.pluralParents
			}
			table[fields[1]] = fields[2]
		case "nonlikely-script-parent":
			if len(fields) != 2 {
				return nil, bad("nonlikely-script-parent takes one field")
			}
			r.NonlikelyScriptParent = fields[1]
		case "cardinal", "ordinal":
			if len(fields) < 2 {
				return nil, bad(fields[0] + " names no locale")
			}
			var cats []Category
			var rules []*Rule
			for _, f := range fields[2:] {
				name, text, _ := strings.Cut(f, " ")
				c, ok := CategoryNamed(name)
				if !ok || c == Other {
					return nil, bad(fmt.Sprintf("bad category %q", name))
				}
				rule, err := ParseRule(text)
				if err != nil {
					return nil, bad(err.Error())
				}
				cats = append(cats, c)
				rules = append(rules, rule)
			}
			set := NewRuleSet(cats, rules)
			table := r.cardinal
			if fields[0] == "ordinal" {
				table = r.ordinal
			}
			for _, tag := range strings.Split(fields[1], ",") {
				table[tag] = set
			}
		default:
			return nil, bad(fmt.Sprintf("unknown record %q", fields[0]))
		}
	}
	if r.Version == "" {
		return nil, fmt.Errorf("the blob names no CLDR release")
	}
	return r, nil
}

// Parent is CLDR's explicit parent of tag, if parentLocales names one.
func (r *Root) Parent(tag string) (string, bool) {
	p, ok := r.parents[tag]
	return p, ok
}

// PluralParent is the parent the plurals component gives tag, if any.
func (r *Root) PluralParent(tag string) (string, bool) {
	p, ok := r.pluralParents[tag]
	return p, ok
}

// Cardinal is the cardinal rule set CLDR keys by tag exactly.
func (r *Root) Cardinal(tag string) (*RuleSet, bool) {
	rs, ok := r.cardinal[tag]
	return rs, ok
}

// Ordinal is the ordinal rule set CLDR keys by tag exactly.
func (r *Root) Ordinal(tag string) (*RuleSet, bool) {
	rs, ok := r.ordinal[tag]
	return rs, ok
}

// CardinalTags lists every tag with cardinal rules, sorted.
func (r *Root) CardinalTags() []string { return sortedKeys(r.cardinal) }

// OrdinalTags lists every tag with ordinal rules, sorted.
func (r *Root) OrdinalTags() []string { return sortedKeys(r.ordinal) }

func sortedKeys(m map[string]*RuleSet) []string {
	out := make([]string, 0, len(m))
	for k := range m {
		out = append(out, k)
	}
	sort.Strings(out)
	return out
}
