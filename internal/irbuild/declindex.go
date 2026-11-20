package irbuild

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// defOf is the def the gen that declares o holds for its declaration, found
// by the declaration (the gen's defsByDecl), or nil when that gen has none:
// it has not declared its types, or o is a second declaration of one name,
// which its own file refuses.
//
// Under substVerify the declaring gen's table by name (`types`) must answer
// the same def for the declaration's name, until every reader finds a def
// by its declaration (package doc, "What a name names").
func (r *typeRegistry) defOf(o *typeOwner) *typeDef {
	owner := r.gens[o.unit]
	if owner == nil {
		return nil
	}
	d := owner.defsByDecl[o.decl]
	if substVerify {
		if byName := owner.types[o.nomi]; byName != d {
			panic(fmt.Sprintf("irbuild: %s declares %s, whose def by its declaration is %s and by its name %s",
				o.fileKey, o.nomi, defLabel(d), defLabel(byName)))
		}
	}
	return d
}

// ifaceDefOf is defOf for an interface declaration (ifacesByDecl).
func (r *typeRegistry) ifaceDefOf(o *typeOwner) *ifaceDef {
	owner := r.gens[o.unit]
	if owner == nil {
		return nil
	}
	d := owner.ifacesByDecl[o.decl]
	if substVerify {
		if byName := owner.ifaces[o.nomi]; byName != d {
			panic(fmt.Sprintf("irbuild: %s declares interface %s, whose def by its declaration is %s and by its name %s",
				o.fileKey, o.nomi, ifaceLabel(d), ifaceLabel(byName)))
		}
	}
	return d
}

// defLabel names a def for a verifier's message: its name and the line of
// its declaration, and whether it mirrors another file's.
func defLabel(d *typeDef) string {
	if d == nil {
		return "none"
	}
	return declLabelOf(d.nomi, d.decl, d.foreign)
}

func ifaceLabel(d *ifaceDef) string {
	if d == nil {
		return "none"
	}
	return declLabelOf(d.nomi, d.decl, d.foreign)
}

func declLabelOf(name string, decl ast.Node, foreign string) string {
	s := name
	if !isNilNode(decl) {
		s += fmt.Sprintf(" (line %d)", decl.LineNum())
	}
	if foreign != "" {
		s += ", a mirror from " + foreign
	}
	return s
}
