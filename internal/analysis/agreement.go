package analysis

import (
	"fmt"
	"slices"
	"sort"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/catalog"
	"github.com/nomi-language/nomi/internal/cldrfull"
	"github.com/nomi-language/nomi/internal/mf2"
	"github.com/nomi-language/nomi/internal/stdlocale"
)

// Agreement is checked over the whole program, because a message may be
// passed any noun the program declares and the set of nouns is closed:
// every noun is a declaration in a file the program reaches. In each locale
// a program's messages are checked in (each message's listed and partial
// locales):
//
//   - every noun has every case form that some message's text in that
//     locale asks for with `:nomi:noun case=...`, the error being the
//     noun's, at its entry;
//   - every selector on a noun's gender (`:nomi:gender`) has an arm for
//     each gender some noun has in that locale, the error being the
//     message's, at the selector, naming the noun that has the gender.
//
// A noun is read in a locale as its own current entry there, else the
// nearest listed ancestor's on its CLDR chain; one with neither (in a
// partial locale, or with its missing entry already reported) asks for
// nothing.

// agreementNoun is one noun of the program as the agreement check reads
// it.
type agreementNoun struct {
	key string
	e   *nounExpansion
}

// nounEntryIn is the entry n is read from in locale, and the catalog it is
// in: its own current one, else that of the nearest listed ancestor whose
// entry is current, else nil.
func (n agreementNoun) entryIn(locale string) (*messageCatalog, *catalog.Entry) {
	source := ""
	if n.e.decl.Body != nil {
		source = n.e.decl.Body.Value
	}
	for i, tag := range stdlocale.Fallbacks(cldrfull.Full(), locale) {
		if tag == n.e.source {
			return nil, nil
		}
		if i > 0 && !slices.Contains(n.e.locales, tag) {
			continue
		}
		for _, cat := range n.e.catalogs {
			if cat.locale != tag {
				continue
			}
			if entry := cat.file.Entry(n.e.decl.Name); nounEntryCurrent(entry, source) {
				return cat, entry
			}
		}
	}
	return nil, nil
}

// CheckAgreement holds every noun of a program to every message, as the
// comment above says, over files, every file of the program by module key
// with its expanded nodes. The errors are by the key of the file they are
// the declaration's of: a missing form the noun's, a missing arm the
// message's.
func CheckAgreement(files map[string][]ast.Node) map[string][]TypeError {
	keys := make([]string, 0, len(files))
	for key := range files {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	var nouns []agreementNoun
	type agreementMessage struct {
		key string
		e   *messageExpansion
	}
	var messages []agreementMessage
	for _, key := range keys {
		for _, n := range files[key] {
			switch d := n.(type) {
			case *ast.OnceBinding:
				if e := nounExpansionOf(d); e != nil && e.decl.Body != nil {
					nouns = append(nouns, agreementNoun{key, e})
				}
			case *ast.FuncDef:
				if e := messageExpansionOf(d); e != nil && e.decl.Body != nil {
					messages = append(messages, agreementMessage{key, e})
				}
			}
		}
	}
	if len(nouns) == 0 || len(messages) == 0 {
		return nil
	}
	var out map[string][]TypeError
	seen := map[string]bool{}
	add := func(key string, te TypeError) {
		id := fmt.Sprintf("%s\x00%d\x00%d\x00%s", te.File, te.Line, te.Col, te.Message)
		if seen[id] {
			return
		}
		seen[id] = true
		if out == nil {
			out = map[string][]TypeError{}
		}
		out[key] = append(out[key], te)
	}
	for _, m := range messages {
		sig := mf2.Signature{Name: m.e.decl.Name}
		for _, p := range m.e.decl.Params {
			kind := mf2.KindOther
			if m.e.wrappers[p.Name] == "noun" {
				kind = mf2.KindNoun
			}
			sig.Params = append(sig.Params, mf2.Param{Name: p.Name, Kind: kind})
		}
		source := m.e.decl.Body.Value
		for _, cat := range m.e.catalogs {
			entry := cat.file.Entry(m.e.decl.Name)
			if entry == nil || !entry.Text.Present || !entry.Source.Present || !mf2.Same(entry.Source.Text, source) {
				continue
			}
			text, errs := mf2.Parse(entry.Text.Text)
			if len(errs) > 0 {
				continue
			}
			cases, selectors := mf2.NounUses(text, sig)
			if len(cases) == 0 && len(selectors) == 0 {
				continue
			}
			loc := pluralLocale(cat.locale, false)
			// The genders the program's nouns have in this locale, each
			// with the first noun that has it.
			genderOf := map[string]agreementNoun{}
			var genders []string
			for _, n := range nouns {
				ncat, nentry := n.entryIn(cat.locale)
				if nentry == nil {
					continue
				}
				if g := nentry.Field(nounGenderKey); g.Present && slices.Contains(loc.Genders, g.Text) {
					if _, ok := genderOf[g.Text]; !ok {
						genderOf[g.Text] = n
						genders = append(genders, g.Text)
					}
				}
				for _, u := range cases {
					if !slices.Contains(loc.CaseNames(), u.Case) || nentry.Field(u.Case).Present {
						continue
					}
					add(n.key, catalogError(ncat, nentry.Span.Start, nentry.Span.End,
						fmt.Sprintf("%s: `%s` has no `%s` form, which `%s` asks for", cat.locale, n.e.decl.Name, u.Case, m.e.decl.Name),
						fmt.Sprintf("add `%s = '''...'''` to `[%s]`: every noun has each form a message in its locale asks for, since a message may be given any noun", u.Case, n.e.decl.Name)))
				}
			}
			for _, s := range selectors {
				has := map[string]bool{}
				for _, k := range s.Keys {
					has[k.Value] = true
				}
				for _, g := range loc.Genders {
					n, used := genderOf[g]
					if !used || has[g] {
						continue
					}
					start, end := entry.Text.Offset(s.Span.Start), entry.Text.Offset(s.Span.End)
					if !entry.Text.Exact {
						start, end = entry.Text.Span.Start, entry.Text.Span.End
					}
					add(m.key, catalogError(cat, start, end,
						fmt.Sprintf("%s: `%s` has no `%s` arm; the noun `%s` is %s in %s", cat.locale, m.e.decl.Name, g, n.e.name, g, loc.Language),
						fmt.Sprintf("a selector on a noun's gender has an arm for every gender the program's nouns have in %s: %s", loc.Language, joinAnd(quoted(genders)))))
				}
			}
		}
	}
	return out
}

// CheckProgramDeclarations is what the program checks over every file's
// keyword declarations once every file is checked: each extension's
// whole-module check (CheckExtensionPrograms) and the agreement of nouns
// and messages (CheckAgreement), by the key of the file each error is
// reported with.
func CheckProgramDeclarations(files map[string][]ast.Node) map[string][]TypeError {
	out := CheckExtensionPrograms(files)
	for key, errs := range CheckAgreement(files) {
		if out == nil {
			out = map[string][]TypeError{}
		}
		out[key] = append(out[key], errs...)
	}
	return out
}
