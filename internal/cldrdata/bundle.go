package cldrdata

import (
	"context"
	"fmt"
	"slices"
	"sort"
	"strings"
	"sync/atomic"
)

// Parts are the parts of the data a program reaches, which decide what a
// bundle carries: a program that never formats a number carries no number
// symbols, and one that touches no locale data carries nothing.
type Parts uint8

const (
	// PartParents is CLDR's parent locales, every one: what
	// Locale.fallbacks answers from for any tag.
	PartParents Parts = 1 << iota
	// PartListedParents is the parent locales a chain can take to reach a
	// selected locale: those whose locale or parent has the language of a
	// selected one. Formatting a locale of another language finds no
	// selected locale on its chain however it walks, so it needs none.
	PartListedParents
	// PartPlurals is the plural rules of the selected locales.
	PartPlurals
	// PartNumbers is the numbering-system digits and each selected locale's
	// number symbols and patterns.
	PartNumbers
	// PartLists is each selected locale's list patterns.
	PartLists
	// PartAvailable is the list of locales the program names
	// (Locale.available).
	PartAvailable
	// PartGrammar is each selected locale's grammatical genders and cases.
	PartGrammar

	// AllParts is every part.
	AllParts = PartParents | PartListedParents | PartPlurals | PartNumbers | PartLists | PartAvailable | PartGrammar
)

// partOf is the part a locale record belongs to.
func partOf(key string) Parts {
	if strings.HasPrefix(key, "list\t") {
		return PartLists
	}
	if key == KeyGenders || key == KeyCases {
		return PartGrammar
	}
	return PartNumbers
}

// Selection is what a bundle carries.
type Selection struct {
	// Locales are the locales a program lists, canonical. Nil selects every
	// locale the data has, each section as it is.
	Locales []string
	// Parts are the parts the program reaches.
	Parts Parts
	// Chain answers a locale's fallbacks, nearest first, itself included,
	// root excluded (stdlocale.Fallbacks over the same data), and
	// PluralChain the chain plural rules are looked up along.
	Chain       func(tag string) []string
	PluralChain func(tag string) []string
	// Embedded, when not nil, are the locales whose number and list
	// records the bundle holds: a browser build's image. The other
	// selected locales keep their plural rules and grammatical features
	// and are named in a `remote` record; their numbers and lists are in
	// locale files.
	Embedded []string
	// File writes a locale file's bundle: only the selected locales'
	// sections, which the program's own data already has the rest for.
	File bool
}

// Select writes the bundle a program carries: the data of sel's locales,
// cut to sel's parts.
//
// With a list of locales, each listed locale's section is written resolved
// (every record it reaches along its chain, so it needs no ancestor beside
// it), then und's; plural rule sets name only the locales on a listed
// locale's plural chain. Without one, every section is written as it is.
// Parents are written whole, since any tag's chain walks them. A bundle with
// no parts is empty.
func (d *Data) Select(sel Selection) []byte {
	if sel.Parts == 0 && sel.Embedded == nil {
		return nil
	}
	var b strings.Builder
	fmt.Fprintf(&b, "nomi-cldr\t%s\ncldr\t%s\n", FormatVersion, d.Version)
	if sel.File {
		sel.Parts &= PartNumbers | PartLists
	}
	if sel.Embedded != nil {
		var remote []string
		for _, tag := range sel.Locales {
			if !slices.Contains(sel.Embedded, tag) {
				remote = append(remote, tag)
			}
		}
		fmt.Fprintf(&b, "remote\t%s\n", strings.Join(remote, ","))
	}
	if sel.Parts&PartAvailable != 0 {
		avail := sel.Locales
		if avail == nil {
			avail = d.Locales()
			// und is root, not a locale a program offers.
			avail = removeTag(avail, "und")
		}
		fmt.Fprintf(&b, "available\t%s\n", strings.Join(avail, ","))
	}
	if sel.Parts&(PartParents|PartListedParents) != 0 {
		keepParent := func(string, string) bool { return true }
		if sel.Parts&PartParents == 0 && sel.Locales != nil {
			languages := map[string]bool{}
			for _, tag := range sel.Locales {
				languages[language(tag)] = true
			}
			keepParent = func(tag, parent string) bool { return languages[language(tag)] || languages[language(parent)] }
		}
		for _, k := range sortedKeys(d.parents) {
			if keepParent(k, d.parents[k]) {
				fmt.Fprintf(&b, "parent\t%s\t%s\n", k, d.parents[k])
			}
		}
		for _, k := range sortedKeys(d.pluralParents) {
			if keepParent(k, d.pluralParents[k]) {
				fmt.Fprintf(&b, "plural-parent\t%s\t%s\n", k, d.pluralParents[k])
			}
		}
		if d.NonlikelyScriptParent != "" {
			fmt.Fprintf(&b, "nonlikely-script-parent\t%s\n", d.NonlikelyScriptParent)
		}
	}
	if sel.Parts&PartPlurals != 0 {
		keep := func(string) bool { return true }
		if sel.Locales != nil {
			wanted := map[string]bool{"und": true}
			for _, tag := range sel.Locales {
				for _, t := range sel.PluralChain(tag) {
					wanted[t] = true
				}
			}
			keep = func(tag string) bool { return wanted[tag] }
		}
		for _, kind := range []struct {
			name string
			sets []setRecord
		}{{"cardinal", d.cardinalSets}, {"ordinal", d.ordinalSets}} {
			for _, s := range kind.sets {
				var tags []string
				for _, t := range s.tags {
					if keep(t) {
						tags = append(tags, t)
					}
				}
				if len(tags) == 0 {
					continue
				}
				fmt.Fprintf(&b, "%s\t%s", kind.name, strings.Join(tags, ","))
				if s.rules != "" {
					b.WriteString("\t" + s.rules)
				}
				b.WriteString("\n")
			}
		}
	}
	sections := sel.Parts & (PartNumbers | PartLists | PartGrammar)
	if sections == 0 {
		return []byte(b.String())
	}
	type section struct {
		tag  string
		recs map[string]string
	}
	var out []section
	if sel.Locales == nil {
		for _, tag := range d.Locales() {
			out = append(out, section{tag, d.locales[tag]})
		}
	} else {
		tags := sel.Locales
		if !slices.Contains(tags, "und") && !sel.File {
			tags = append(append([]string(nil), tags...), "und")
		}
		for _, tag := range tags {
			recs := map[string]string{}
			for _, key := range d.keysOn(sel.Chain(tag)) {
				if v, _, ok := d.Resolve(sel.Chain(tag), key); ok {
					recs[key] = v
				}
			}
			out = append(out, section{tag, recs})
		}
	}
	systems := map[string]bool{}
	for _, s := range out {
		// A locale a browser build leaves in a file keeps only its
		// grammatical features here.
		keep := sections
		if sel.Embedded != nil && s.tag != "und" && !slices.Contains(sel.Embedded, s.tag) {
			keep &= PartGrammar
		}
		var keys []string
		for _, key := range sortedKeys(s.recs) {
			if partOf(key)&keep != 0 {
				keys = append(keys, key)
			}
		}
		if len(keys) == 0 && s.tag != "und" && sel.Embedded != nil {
			continue
		}
		fmt.Fprintf(&b, "locale\t%s\n", s.tag)
		for _, key := range keys {
			if sys, ok := strings.CutPrefix(key, "symbols\t"); ok {
				systems[sys] = true
			}
			fmt.Fprintf(&b, "%s\t%s\n", key, s.recs[key])
		}
	}
	if sections&PartNumbers != 0 {
		for _, sys := range sortedKeys(systems) {
			if ds, ok := d.digits[sys]; ok {
				fmt.Fprintf(&b, "digits\t%s\t%s\n", sys, strings.Join(ds, ""))
			}
		}
	}
	return []byte(b.String())
}

// language is a tag's language subtag.
func language(tag string) string {
	lang, _, _ := strings.Cut(tag, "-")
	return lang
}

// keysOn is every record key a locale on chain, or und, holds.
func (d *Data) keysOn(chain []string) []string {
	seen := map[string]bool{}
	for _, tag := range append(append([]string(nil), chain...), "und") {
		for k := range d.locales[tag] {
			seen[k] = true
		}
	}
	keys := make([]string, 0, len(seen))
	for k := range seen {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	return keys
}

func removeTag(tags []string, tag string) []string {
	out := tags[:0:0]
	for _, t := range tags {
		if t != tag {
			out = append(out, t)
		}
	}
	return out
}

type dataKey struct{}

// WithData is ctx carrying d, the data a machine's std adapters read.
func WithData(ctx context.Context, d *Data) context.Context {
	if d == nil {
		return ctx
	}
	return context.WithValue(ctx, dataKey{}, d)
}

// From is the data ctx carries, the data in its Store first, or Default's
// when it carries none.
func From(ctx context.Context) *Data {
	if s := StoreFrom(ctx); s != nil {
		return s.Data()
	}
	if ctx != nil {
		if d, ok := ctx.Value(dataKey{}).(*Data); ok {
			return d
		}
	}
	return Default()
}

var defaultData atomic.Pointer[func() *Data]

// SetDefault makes load's data the data a machine that was given none
// reads, loaded when first asked for. internal/cldrfull sets every locale's
// data; a runner, which links no cldrfull, has none and reads Empty.
func SetDefault(load func() *Data) { defaultData.Store(&load) }

var empty = Empty()

// Default is the data SetDefault set, or Empty.
func Default() *Data {
	if load := defaultData.Load(); load != nil {
		return (*load)()
	}
	return empty
}
