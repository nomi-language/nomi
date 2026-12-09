package analysis

import (
	"fmt"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/parser"
)

// A name ends in `?` only when it holds a Bool or a function that returns
// Bool (spec §2 *Naming Conventions*): `List.empty?(items)`, `near? = a >
// b`. The lexer takes one `?` at the end of a lowercase name, and the case
// checks (requireSnakeCase) read past it. Whether the name may have it is
// decided by its type, in two places:
//
//   - A function's name ends in `?` exactly when its result type is Bool.
//     Each function form's signature is checked where its type is built,
//     beside functionTypeParamErrors (predicateNameErrors), so the rule
//     holds both ways at the declaration of a file-level or nested `fn`, a
//     `host fn`, an interface function and a function of an inherent
//     block. A function of an interface's impl has the name its interface
//     gives it, so it is checked there.
//   - A value's name (a parameter, a binding, a name a pattern binds, a
//     field, a `once`) may end in `?` when its type is Bool or a function
//     type whose result is Bool, and need not. valueNameError decides it,
//     once the checker has settled the file's types (checkValueNames), for
//     every value the file declares, and where an anonymous struct's field
//     gets its type.
//
// A module's name has no `?`, and an import alias has one exactly when the
// name it renames does (refuseQuestionMark).

// MissingQuestionMarkCode tags the error at the name of a function whose
// result type is Bool and whose name does not end in `?`. Args are the
// name and the name it should have. Fix renames the function.
const MissingQuestionMarkCode = "missing-question-mark"

// StrayQuestionMarkCode tags the error at a name that ends in `?` and holds
// neither a Bool nor a function that returns Bool: a function with another
// result, a parameter, a binding or a field of another type, a module, or
// an import alias of a name without one. Args are the name and the name
// without its `?`. Fix renames it.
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
	return []TypeError{strayQuestionMark(name, line, col,
		fmt.Sprintf("only a function that returns Bool is named with a `?`, and `%s` is a function that returns `%s`", name, ret.String()))}
}

// valueNameError is the error at the name of a value, declared at line:col
// with type t, that ends in `?` and holds neither a Bool nor a function that
// returns Bool. kind says what the name names, as requireSnakeCase's does
// ("parameter name"). A nil t, or one still unsolved, is a type that
// already failed, and reports nothing more.
func valueNameError(name string, line, col int, kind string, t Type) (TypeError, bool) {
	if !strings.HasSuffix(name, "?") || IsSynthesizedLine(line) {
		return TypeError{}, false
	}
	t = resolveTypeVar(t)
	held := t
	if ft, ok := t.(*FuncType); ok {
		held = resolveTypeVar(ft.Return)
	}
	if held == nil || IsExactlyBool(held) {
		return TypeError{}, false
	}
	if _, unsolved := held.(*TypeVar); unsolved {
		return TypeError{}, false
	}
	return strayQuestionMark(name, line, col, strayValueMessage(name, fmt.Sprintf("%s of type `%s`", namedThing(kind), t.String()))), true
}

// valueNameKinds are the kinds of the symbols a file declares that hold a
// value, with the kind each is named as in valueNameError's message.
var valueNameKinds = map[SymbolKind]string{
	SymbolParam:   "parameter name",
	SymbolBinding: "binding name",
	SymbolField:   "field name",
	SymbolOnce:    "once binding name",
}

// checkValueNames reports each value the file declares whose name ends in
// `?` and whose type, settled now, holds neither a Bool nor a function that
// returns Bool (valueNameError). It runs once the file's types are settled,
// so a lambda's parameter and a pattern's name have the type their use
// solved. A symbol an import binds is its declaring file's to check.
func (c *checker) checkValueNames() {
	var errs []TypeError
	for pos, sym := range c.fa.Definitions {
		kind, ok := valueNameKinds[sym.Kind]
		if !ok || sym.Resolved != nil || !strings.HasSuffix(sym.Name, "?") {
			continue
		}
		if e, bad := valueNameError(sym.Name, pos.Line, pos.Col, kind, sym.Type); bad {
			errs = append(errs, e)
		}
	}
	slices.SortFunc(errs, func(a, b TypeError) int {
		if a.Line != b.Line {
			return a.Line - b.Line
		}
		return a.Col - b.Col
	})
	c.errors = append(c.errors, errs...)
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

// strayQuestionMark is the error at a name with a `?` that may not have one,
// with message saying why.
func strayQuestionMark(name string, line, col int, message string) TypeError {
	want := strings.TrimSuffix(name, "?")
	return TypeError{
		Line: line, Col: col,
		Message: message,
		Hints:   []string{fmt.Sprintf("name it `%s`", want)},
		Code:    StrayQuestionMarkCode,
		Args:    []string{name, want},
		Fix:     renameFix(name, line, col, want),
	}
}

// strayValueMessage is the message of the error at name, which is not a
// function's and may not end in `?`; what says what it is.
func strayValueMessage(name, what string) string {
	return fmt.Sprintf("a name ends in `?` only when it holds a Bool or a function that returns Bool, and `%s` is %s", name, what)
}

// namedThing is how a stray `?` names the kind of thing a name names,
// given the kind a naming error gives it: "parameter name" is "a
// parameter", "import alias" is "an import alias" and "once binding name"
// is "a once binding".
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
