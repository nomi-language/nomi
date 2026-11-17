package irbuild

import (
	"reflect"
	"slices"

	"github.com/nomi-language/nomi/internal/ast"
)

// Which children of a node are evaluated whenever the node is.
//
// exitingOperand lifts a region every path of which leaves out of the
// construct that would read it, which is right only for a child that is
// always evaluated: lifting one out of an arm or a lambda would run it
// when the program does not. So every field of every node type that can
// hold a child (ast.NodeChildFields) is given a class in operandFields,
// and evaluatedOperands reads nothing else. A node type or field added to
// the AST has no class: TestEveryChildFieldHasAnOperandClass fails naming
// it, and evaluatedOperands panics on it, until someone decides.

// operandClass says how a node evaluates the children in one of its fields.
type operandClass uint8

const (
	// operandNow: evaluated whenever the node is, before anything reads the
	// node's value. Searched, and lowered for its effects when it stands
	// before the region.
	operandNow operandClass = iota + 1
	// operandLater: evaluated only sometimes, or later, or once per case:
	// a body that runs when it is called, an arm, a binding's `else`, a
	// declaration's parts. Never searched. A field whose evaluation is not
	// settled belongs here: an operand left unsearched declines, and one
	// searched wrongly runs when it should not.
	operandLater
	// operandNames: names something and evaluates nothing: a type, a
	// pattern, a field's name, the app field a `with` overrides.
	operandNames
	// operandScoped: a block's statements, which run in the block's scope.
	// blockLeaves reads them as the block's own lead and tail, so the
	// block is itself the region (exitingRegion) or holds none.
	operandScoped
)

// operandRule is a field's class, or for a field whose class depends on
// the node, the function that answers it for one child.
type operandRule struct {
	class operandClass
	of    func(parent, child ast.Node) operandClass
}

var (
	now    = operandRule{class: operandNow}
	later  = operandRule{class: operandLater}
	names  = operandRule{class: operandNames}
	scoped = operandRule{class: operandScoped}

	// rightOperand is the right side of a binary: evaluated, except that
	// `and` and `or` evaluate it only for some left values, and a pipe's
	// stage is no expression until the source is spliced into it (the
	// stage call's arguments are the pipe's operands, evaluatedOperands).
	rightOperand = operandRule{of: func(parent, _ ast.Node) operandClass {
		switch parent.(*ast.Binary).Op {
		case "and", "or", "|>":
			return operandLater
		}
		return operandNow
	}}

	// calleeOperand is a call's callee: a name (`f`, `io.print`,
	// `List.length`, `.Some`) says which function and evaluates nothing;
	// any other expression (`pick(x)(1)`, `(table.at(i))(1)`) is evaluated
	// before the arguments.
	calleeOperand = operandRule{of: func(_, child ast.Node) operandClass {
		if plainName(child) {
			return operandNames
		}
		return operandNow
	}}
)

// plainName reports whether n is a name or a dotted name: nothing is
// evaluated to say what it names.
func plainName(n ast.Node) bool {
	switch v := n.(type) {
	case *ast.Ident, *ast.TypeIdent, *ast.SelfExpr, *ast.DotVariant:
		return true
	case *ast.FieldAccess:
		return v != nil && plainName(v.Object)
	}
	return false
}

// operandFields classifies every field of every AST node type that can
// hold a child, by the Go type's name and the field's.
var operandFields = map[string]map[string]operandRule{
	// Expressions.
	"Ascription":          {"Value": now, "Type": names},
	"Binary":              {"Left": now, "Right": rightOperand},
	"Call":                {"Func": calleeOperand, "Args": now, "TypeArgs": names},
	"Capture":             {"Body": later},
	"Case":                {"Value": now, "Branches": later},
	"ConcurrentBlock":     {"Body": later},
	"Dbg":                 {"Expr": now},
	"FieldAccess":         {"Object": now, "Field": names},
	"FieldAccessor":       {"Path": names},
	"GroupedExpr":         {"Expr": now},
	"If":                  {"Cond": now, "CondPattern": names, "Then": later, "Else": later},
	"Is":                  {"Value": now, "Pattern": names},
	"Lambda":              {"Params": later, "Body": later},
	"ListLit":             {"TypeName": names, "Items": now, "Spreads": now},
	"MapLit":              {"TypeName": names, "Entries": now, "Spreads": now},
	"NamedArg":            {"Value": now},
	"RangeLit":            {"Start": now, "End": now},
	"StringInterp":        {"Parts": now},
	"StructLit":           {"TypeName": names, "Fields": now, "Positional": now, "Spread": now},
	"TaggedString":        {"Parts": now},
	"Tap":                 {"Lambda": later, "Capture": later, "Name": names},
	"Then":                {"Lambda": later, "Capture": later},
	"Todo":                {"Reason": names},
	"TryOp":               {"Expr": now},
	"TupleLit":            {"Items": now},
	"Unary":               {"Right": now},
	"UncheckedRefinement": {"Value": now},
	"Unreachable":         {"Reason": names},
	"Unwrap":              {"Expr": now},
	// What a generated `try_from` holds: the rule is a function, and only
	// one of the two parent checks applies.
	"RefinementRule":        {"Rule": later, "Value": now},
	"RefinementParentCheck": {"Parent": names, "Refined": later, "Plain": later},

	// Statements.
	"Assertion":           {"Expr": now},
	"Binding":             {"TypeAnnotation": names, "Value": now},
	"BindingElse":         {"Block": later, "Arms": later},
	"Block":               {"Stmts": scoped},
	"Break":               {"Value": now},
	"Continue":            {"Value": now},
	"Defer":               {"Call": now},
	"DistinctDestructure": {"TypeNameExpr": names, "Binding": names, "Value": now},
	"ExprStmt":            {"Expr": now},
	"PatternBinding":      {"Pattern": names, "Value": now, "Else": later},
	"PatternDestructure":  {"Pattern": names, "Value": now},
	"Return":              {"Value": now},
	"StructDestructure":   {"Fields": names, "Value": now},
	"TupleDestructure":    {"Bindings": names, "Discards": names, "Value": now},
	"With":                {"Target": names, "Value": now},
	// `subtests` runs its name and body once per row, and irsubtests.go
	// lowers its rows.
	"Subtests":      {"Rows": later, "Pattern": names, "Name": later, "Body": later},
	"GroupSubtests": {"Rows": later, "Pattern": names, "Name": later},

	// Patterns.
	"AsPattern":     {"Pattern": names},
	"EnumPattern":   {"Variant": names, "Payload": names},
	"ListPattern":   {"TypeName": names, "Heads": names, "TailSpread": names, "Tails": names},
	"MapPattern":    {"TypeName": names, "Entries": names},
	"OrPattern":     {"Alternatives": names},
	"StructPattern": {"TypeName": names, "Fields": names},
	"TuplePattern":  {"Patterns": names},

	// Types.
	"AnonStructType":     {"Fields": names},
	"ConjunctionType":    {"Members": names},
	"FuncType":           {"Params": names, "Return": names},
	"GenericType":        {"Params": names},
	"QualifiedType":      {"Member": names},
	"RefinementBaseType": {"Params": names},

	// Declarations, which run nothing where they stand: what they name is
	// operandNames, and a body, a default, a rule or a test is
	// operandLater.
	"AttachedTest": {"Body": later},
	"Decorator":    {"Args": later, "Options": later},
	"EmbedDecl":    {"Body": later},
	"EnumDef": {"AttachedTests": later, "Decorators": later, "TypeParams": names, "WhereClauses": names,
		"Variants": later, "Items": later},
	"ExternFunc": {"AttachedTests": later, "TypeParams": names, "Params": later, "ReturnTypeExpr": names,
		"WhereClauses": names, "ImplIface": names},
	"ExternType": {"TypeParams": names, "WhereClauses": names, "AttachedTests": later, "Decorators": later,
		"Items": later},
	"FuncDef": {"AttachedTests": later, "Decorators": later, "TypeParams": names, "Params": later,
		"ReturnTypeExpr": names, "WhereClauses": names, "Body": later, "ImplIface": names},
	"ImplBlock": {"AttachedTests": later, "Interface": names, "Receiver": names, "Generics": names,
		"WhereClauses": names, "Items": later},
	"ImplConformance": {"AttachedTests": later, "Interface": names, "Interfaces": names, "Receiver": names,
		"Options": later, "Generics": names, "WhereClauses": names},
	"ImportBlock":  {"Entries": names},
	"ImportStmt":   {"ModulePath": names, "Names": names, "Aliases": names, "ModuleAlias": names},
	"InterfaceDef": {"AttachedTests": later, "TypeParams": names, "WhereClauses": names, "Methods": later},
	"InterfaceMethod": {"TypeParams": names, "Params": later, "ReturnTypeExpr": names, "Body": later,
		"WhereClauses": names},
	"KeywordDecl": {"Params": later, "ReturnTypeExpr": names, "Body": later},
	"OnceBinding": {"AttachedTests": later, "TypeAnnotation": names, "Value": later},
	"StructDef": {"AttachedTests": later, "Decorators": later, "TypeParams": names, "WhereClauses": names,
		"Fields": later, "Items": later, "Rule": later},
	"TestDecl": {"Subtests": later, "Clock": later, "Boot": later, "Setup": later, "ContextPattern": names,
		"Body": later},
	"TypeAlias": {"AttachedTests": later, "TargetTypeExpr": names, "Bounds": names, "TypeParams": names,
		"WhereClauses": names},
	"TypeDef": {"AttachedTests": later, "Decorators": later, "TypeParams": names, "InnerTypeExpr": names,
		"MoreParents": names, "WhereClauses": names, "Rule": later, "Items": later},
}

// evaluatedOperands is the nodes directly beneath n that are evaluated
// whenever n is (operandNow in operandFields), in the order they are: the
// order written, which is Nomi's, except that a collection literal
// evaluates its spreads before its elements (irspread.go). A named
// argument is its value, and a pipe's operands are its source and then a
// stage call's own operands.
func evaluatedOperands(n ast.Node) []ast.Node {
	if isNilNode(n) {
		return nil
	}
	node := reflect.TypeOf(n).Elem().Name()
	fields := operandFields[node]
	var out []ast.Node
	ast.FieldChildren(n, func(field string, c ast.Node) {
		rule, classified := fields[field]
		if !classified {
			panic("irbuild: " + node + "." + field + " has no operand class; add it to operandFields (operands.go)")
		}
		class := rule.class
		if rule.of != nil {
			class = rule.of(n, c)
		}
		if class != operandNow {
			return
		}
		if arg, isNamed := c.(*ast.NamedArg); isNamed {
			// `f(b: x)`: the argument is its value.
			c = arg.Value
		}
		out = append(out, c)
	})
	out = inEvaluationOrder(n, out)
	if pipe, isPipe := n.(*ast.Binary); isPipe && pipe.Op == "|>" {
		if stage, isCall := pipe.Right.(*ast.Call); isCall {
			out = append(out, evaluatedOperands(stage)...)
		}
	}
	return out
}

// inEvaluationOrder sorts the operands of n as n evaluates them: as
// written, a collection literal's spreads first.
func inEvaluationOrder(n ast.Node, operands []ast.Node) []ast.Node {
	if len(operands) < 2 {
		return operands
	}
	var spreads []ast.Spread
	switch v := n.(type) {
	case *ast.ListLit:
		spreads = v.Spreads
	case *ast.MapLit:
		spreads = v.Spreads
	}
	type placed struct {
		n         ast.Node
		spread    bool
		line, col int
	}
	at := make([]placed, len(operands))
	for i, c := range operands {
		line, col := nodePos(c)
		at[i] = placed{n: c, line: line, col: col}
		for _, sp := range spreads {
			at[i].spread = at[i].spread || sp.Head == c
		}
	}
	slices.SortStableFunc(at, func(a, b placed) int {
		if a.spread != b.spread {
			if a.spread {
				return -1
			}
			return 1
		}
		if a.line != b.line {
			return a.line - b.line
		}
		return a.col - b.col
	})
	for i, p := range at {
		operands[i] = p.n
	}
	return operands
}
