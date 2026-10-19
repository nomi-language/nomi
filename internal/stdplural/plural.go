// Package stdplural is std/plural's host implementation: CLDR plural rule
// selection over Nomi's CLDR data (internal/cldrdata).
//
// A locale's rules are the first rule set found along its plural fallback
// chain (stdlocale.PluralFallbacks), and root's (`und`, every number is
// `other`) when none is. Categories cross as their position in std/plural's
// `PluralCategory` declaration, which is cldrdata.Category's numbering.
package stdplural

import (
	"strconv"

	"github.com/nomi-language/nomi/internal/cldrdata"
	"github.com/nomi-language/nomi/internal/stdlocale"
)

// rules is the rule set of one kind for locale.
func rules(locale string, lookup func(*cldrdata.Root, string) (*cldrdata.RuleSet, bool)) *cldrdata.RuleSet {
	root := cldrdata.Embedded()
	for _, tag := range append(stdlocale.PluralFallbacks(locale), "und") {
		if rs, ok := lookup(root, tag); ok {
			return rs
		}
	}
	return cldrdata.NewRuleSet(nil, nil)
}

func cardinalRules(locale string) *cldrdata.RuleSet {
	return rules(locale, (*cldrdata.Root).Cardinal)
}

func ordinalRules(locale string) *cldrdata.RuleSet {
	return rules(locale, (*cldrdata.Root).Ordinal)
}

// FFICardinalTag is the cardinal category of value in locale. value is a
// Decimal's Display text, whose fraction digits are the visible ones.
func FFICardinalTag(locale, value string) int64 {
	ops, err := cldrdata.ParseOperands(value)
	if err != nil {
		return int64(cldrdata.Other)
	}
	return int64(cardinalRules(locale).Select(ops))
}

// FFIOrdinalTag is the ordinal category of value in locale.
func FFIOrdinalTag(locale string, value int64) int64 {
	ops, err := cldrdata.ParseOperands(strconv.FormatInt(value, 10))
	if err != nil {
		return int64(cldrdata.Other)
	}
	return int64(ordinalRules(locale).Select(ops))
}

// FFICardinalTags lists the cardinal categories locale's rules can select.
func FFICardinalTags(locale string) []int64 { return tags(cardinalRules(locale)) }

// FFIOrdinalTags lists the ordinal categories locale's rules can select.
func FFIOrdinalTags(locale string) []int64 { return tags(ordinalRules(locale)) }

func tags(rs *cldrdata.RuleSet) []int64 {
	var out []int64
	for _, c := range rs.Categories() {
		out = append(out, int64(c))
	}
	return out
}
