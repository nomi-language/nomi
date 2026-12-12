package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// DerivableInterfaces lists the names of the interfaces `derive` writes,
// in the order of spec §12's *Derivable interfaces* table.
func DerivableInterfaces() []string {
	names := make([]string, len(derivableInterfaces))
	for i, d := range derivableInterfaces {
		names[i] = d.Name
	}
	return names
}

// DeriveHomeModule is the stdlib module that declares a derivable
// interface (`std/json` for `ToJson`), or "".
func DeriveHomeModule(iface string) string {
	return deriveProtocolHomeModule[iface]
}

// DeriveTakes reports whether `derive iface for <decl>` can be synthesized
// for the type declaration's shape (deriveShapeError).
func DeriveTakes(iface string, decl ast.Node) bool {
	return deriveShapeError(iface, decl) == ""
}

// deriveShapeError says why `derive iface for <decl>` cannot be synthesized
// for the type declaration's shape, or "" when it can. Two interfaces
// restrict it: `Variants`, to an enum without type parameters whose
// variants all carry no data (variantsDeriveError), and `FromJson`, which
// builds no `type` with a rule (fromJsonDeriveError). The derive's lowering
// reports the reason at the derive, and writes nothing for it.
func deriveShapeError(iface string, decl ast.Node) string {
	switch iface {
	case "Variants":
		return variantsDeriveError(decl)
	case "FromJson":
		return fromJsonDeriveError(decl)
	}
	return ""
}

// fromJsonDeriveError says why `derive FromJson for <decl>` cannot be
// synthesized, or "" when it can. A derived `from_json` of a distinct type
// reads the inner value and wraps it, and a `type` with a rule of its own
// is built only from a literal or through its `option_from`: the value read
// may break the rule. A `type` over a subtype with no rule of its own reads
// the subtype, which std's readers check.
func fromJsonDeriveError(decl ast.Node) string {
	td, ok := decl.(*ast.TypeDef)
	if !ok || td.Subtype || td.Rule == nil || td.InnerTypeExpr == nil {
		return ""
	}
	return fmt.Sprintf("`derive FromJson for %s`: `%s` is a validated type, and a value read from JSON may not satisfy its rule `%s`; "+
		"write `impl FromJson for %s` by hand, and build the value with `%s.option_from(...)`",
		td.Name, td.Name, RuleText(td.Rule), td.Name, td.Name)
}

// DerivedJSONKeys reports whether decl, a type declaration, derives iface
// (`ToJson` or `FromJson`), and the JSON object key the derived impl uses
// for a field of the given Nomi name, after its `rename_all` option.
func DerivedJSONKeys(decl ast.Node, iface string) (key func(field string) string, derived bool) {
	var decorators []ast.Decorator
	switch d := decl.(type) {
	case *ast.StructDef:
		decorators = d.Decorators
	case *ast.EnumDef:
		decorators = d.Decorators
	case *ast.TypeDef:
		decorators = d.Decorators
	default:
		return nil, false
	}
	for _, dec := range decorators {
		if dec.Name != "derive" {
			continue
		}
		for _, arg := range dec.Args {
			if deriveArgName(arg) == iface {
				opts := parseDeriveOptionsForSynthesis(iface, dec.Options)
				return func(field string) string { return jsonFieldName(field, opts) }, true
			}
		}
	}
	return nil, false
}
