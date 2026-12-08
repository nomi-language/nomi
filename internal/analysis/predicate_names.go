package analysis

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/parser"
)

// The name of a function whose result type is Bool ends in `?`, and no
// other name does (spec §2 *Naming Conventions*): `List.empty?(items)`.
// The lexer takes one `?` at the end of a lowercase name. Each function
// form's signature is checked where its type is built, beside
// functionTypeParamErrors (predicateNameErrors), so the rule holds both ways
// at the declaration of a file-level or nested `fn`, a `host fn`, an
// interface function and a function of an inherent block. A function of an
// interface's impl has the name its interface gives it, so it is checked
// there. Every other name has its case checked by requireSnakeCase, which
// refuses a `?`.

// MissingQuestionMarkCode tags the error at the name of a function whose
// result type is Bool and whose name does not end in `?`. Args are the
// name and the name it should have. Fix renames the function.
const MissingQuestionMarkCode = "missing-question-mark"

// StrayQuestionMarkCode tags the error at a name that ends in `?` and is not
// the name of a function whose result type is Bool: a function with another
// result, a parameter, a binding, a field, a `once`, a module, or an import
// alias of a name without one. Args are the name and the name without its
// `?`. Fix renames it.
const StrayQuestionMarkCode = "stray-question-mark"

// IsExactlyBool reports whether t is std's Bool itself: not a type
// parameter some call instantiates at Bool, and not a subtype of Bool. A
// function whose result type it holds for is named with a `?`.
func IsExactlyBool(t Type) bool {
	if t == nil {
		return false
	}
	if t == TypeBool {
		return true
	}
	et, ok := t.(*EnumType)
	return ok && et.Name == "Bool" && et.Origin == "std/bool"
}

// predicateNameErrors holds the function named name, declared at line:col,
// whose resolved result type is ret, to the rule: its name ends in `?`
// exactly when ret is Bool. A nil ret is a result type that already failed
// to resolve, and a name the compiler wrote is no source's to follow the
// rule.
func predicateNameErrors(name string, line, col int, ret Type) []TypeError {
	if name == "" || ret == nil || IsSynthesizedLine(line) {
		return nil
	}
	asks := strings.HasSuffix(name, "?")
	if IsExactlyBool(ret) == asks {
		return nil
	}
	if !asks {
		return []TypeError{missingQuestionMark(name, line, col)}
	}
	return []TypeError{strayQuestionMark(name, line, col, fmt.Sprintf("a function that returns `%s`", ret.String()))}
}

// missingQuestionMark is the error at the name of a function that returns
// Bool and is named without a `?`.
func missingQuestionMark(name string, line, col int) TypeError {
	want := name + "?"
	return TypeError{
		Line: line, Col: col,
		Message: fmt.Sprintf("a function that returns Bool is named with a `?`: `%s` is `%s`", name, want),
		Hints:   []string{"the `?` is part of the name, written wherever the function is named: `List.empty?(items)`"},
		Code:    MissingQuestionMarkCode,
		Args:    []string{name, want},
		Fix:     renameFix(name, line, col, want),
	}
}

// strayQuestionMark is the error at a name with a `?` that is not the name
// of a function returning Bool; what names what kind of thing it is.
func strayQuestionMark(name string, line, col int, what string) TypeError {
	want := strings.TrimSuffix(name, "?")
	return TypeError{
		Line: line, Col: col,
		Message: fmt.Sprintf("only a function that returns Bool is named with a `?`, and `%s` is %s", name, what),
		Hints:   []string{fmt.Sprintf("name it `%s`", want)},
		Code:    StrayQuestionMarkCode,
		Args:    []string{name, want},
		Fix:     renameFix(name, line, col, want),
	}
}

// namedThing is how strayQuestionMark names the kind of thing a name names,
// given the kind a naming error gives it: "parameter name" is "a parameter",
// "import alias" is "an import alias" and "once binding name" is "a once
// binding".
func namedThing(kind string) string {
	k := strings.TrimSuffix(kind, " name")
	if k != "" && strings.IndexByte("aeiu", k[0]) >= 0 {
		return "an " + k
	}
	return "a " + k
}

// renameFix is the fix that renames the declaration named name at line:col
// to want, and every use of it.
func renameFix(name string, line, col int, want string) *parser.Fix {
	fix := parser.Replace(fmt.Sprintf("Rename to `%s`", want), line, col, line, col+len(name), want)
	fix.Rename = true
	return fix
}
