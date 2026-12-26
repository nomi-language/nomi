package analysis

import (
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// Pattern coverage by constructor matrix (Maranget's usefulness check).
//
// A set of patterns over a type is exhaustive when no value escapes every
// pattern, and an arm is dead when no value its pattern matches escapes the
// patterns above it. Both are one question, whether some value one pattern
// matches escapes the others, asked of a catch-all for the first
// (uncoveredValue). The check works on a matrix: one row per pattern, one
// column per component still to be examined. At each step the first column's
// type decides how values split into constructors:
//
//   - An enum splits into its variants; a variant's payload (or its fields,
//     as an anonymous struct) becomes a new column.
//   - A tuple, struct or distinct type has one constructor whose components
//     are its elements, fields or wrapped value.
//   - A list or a vector splits by length: lengths 0 through M-1 exactly,
//     and M or more, where M is the longest length any pattern in the column
//     tells apart.
//   - Every other type (Int, String, Codepoint, Map, Set, ...) has no finite
//     constructor set, so a literal, a string prefix, a map pattern or a set
//     pattern never covers it: only rows with a catch-all there go on. Asked
//     of a literal or a string prefix, rows whose literal covers it do too
//     (literalCovers).
//   - A value of a subtype is its base's, so a column of a subtype splits
//     as its base does: a Round over `enum Shape` into every variant of
//     Shape, since no rule says which of them a Round can be.
//   - A pattern that tests a subtype's rules, `Even(e)` over an Int, covers
//     only the values that pass, at any type: it names no constructor and is
//     no catch-all (patternTestsSubtype). One that tests nothing, `Even(e)`
//     over an Even, is the pattern it holds, in the same column
//     (firstColumn).
//
// When the column's patterns name every constructor, each constructor is
// checked on the rows that match it. Otherwise only the catch-all rows can
// cover the constructors nobody named. A pattern that does not fit its
// column's type is an error reported by checkPattern; here it counts as a
// catch-all so one mistake does not also report a coverage error, and as
// matching nothing when the question is whether an arm is dead.

// patCtor is one constructor of a column's type: what a pattern must name
// to match it, and the types of the components a match exposes.
type patCtor struct {
	// variant is the enum variant or distinct type name; listLen is a list
	// length class, with listOpen meaning "this length or more". A vector's
	// open class exposes its first listLen-listTail elements and its last
	// listTail ones, for a list as for a vector.
	variant  string
	listLen  int
	listOpen bool
	listTail int
	subTypes []Type
	render   func(subs []string) string
}

// uncoveredValue returns a value of the given column types that the patterns
// of asked match, one per column, and no row does, rendered one string per
// column, and whether there is one. Asked of a catch-all in every column, it
// is a value the rows miss, and they are exhaustive when there is none
// (patternsExhaustiveOver). Asked of an arm's pattern over the rows of the
// arms above it, it is a value that arm runs for, and with none the arm is
// dead (checkPatternReached), which is the question when reached is not nil.
func (c *checker) uncoveredValue(tys []Type, rows [][]ast.Node, asked []ast.Node, reached *patternReach) ([]string, bool) {
	coverageWork.add(1 + len(rows))
	if len(tys) == 0 {
		return []string{}, len(rows) == 0
	}
	// A pattern is asked whether it tests a subtype's rules against the
	// column's own type, value. Its constructors are its base's: a value of
	// a subtype is taken apart as its base's is.
	value := resolveTypeVar(tys[0])
	rows = c.firstColumn(value, rows)
	head := c.askedPattern(value, asked[0])
	if or, isOr := head.(*ast.OrPattern); isOr {
		return c.uncoveredAlternative(tys, rows, or, asked[1:], reached)
	}
	t := resolveTypeVar(SubtypeBase(value))
	column := make([]ast.Node, len(rows), len(rows)+1)
	for i, r := range rows {
		column[i] = r[0]
	}
	if !isCatchAllPattern(head) {
		// The lengths of a list that head tells apart are told apart too.
		column = append(column, head)
	}
	ctors := c.patternCtors(t, column)
	column = column[:len(rows)]
	// split is the constructors to look into one by one: the ones head
	// names, or all of them when head names none and the rows name each.
	split := c.namedCtors(t, ctors, head)
	var unused *patCtor
	if len(split) == 0 && len(ctors) > 0 {
		// head matches no more than a catch-all does.
		head = nil
		used := 0
		for i, ctor := range ctors {
			if c.columnNames(t, ctor, column) {
				used++
			} else if unused == nil {
				unused = &ctors[i]
			}
		}
		if unused == nil {
			split = ctors
		} else if used == 0 {
			unused = nil
		}
	}
	if len(split) > 0 {
		var first []string
		for _, ctor := range split {
			var sub [][]ast.Node
			for _, r := range rows {
				if args, ok := c.specializePattern(t, ctor, r[0]); ok {
					sub = append(sub, append(args, r[1:]...))
				}
			}
			args, _ := c.specializePattern(t, ctor, head)
			w, missing := c.uncoveredValue(append(append([]Type{}, ctor.subTypes...), tys[1:]...), sub, append(args, asked[1:]...), reached)
			if missing && first == nil {
				n := len(ctor.subTypes)
				first = append([]string{ctor.render(w[:n])}, w[n:]...)
				if !reached.everyAlternative() {
					break
				}
			}
		}
		return first, first != nil
	}
	var def [][]ast.Node
	for _, r := range rows {
		if c.coversColumn(value, t, ctors, r[0], reached == nil) || head != nil && literalCovers(t, r[0], head) {
			def = append(def, r[1:])
		}
	}
	w, missing := c.uncoveredValue(tys[1:], def, asked[1:], reached)
	if !missing {
		return nil, false
	}
	shown := "_"
	if unused != nil {
		wild := make([]string, len(unused.subTypes))
		for j := range wild {
			wild[j] = "_"
		}
		shown = unused.render(wild)
	}
	return append([]string{shown}, w...), true
}

// patternReach is what uncoveredValue is asked when it is asked whether a
// pattern can match, and not whether the rows are exhaustive. A pattern in a
// row covers a value then only when it is known to: one that does not fit
// its column's type, or stands over a type not known, covers nothing.
type patternReach struct {
	// alternatives holds, for each alternative of an `or` pattern asked
	// about, whether some value reaches it: one the alternative matches, and
	// neither a row nor an earlier alternative does. An alternative the
	// matrix never came to, inside a pattern it does not take apart, is not
	// in it. Nil when the pattern asked about holds no `or`.
	alternatives map[ast.Node]bool
}

// everyAlternative reports whether the answer needs every value looked for,
// and not only the first found.
func (r *patternReach) everyAlternative() bool { return r != nil && r.alternatives != nil }

// uncoveredAlternative is uncoveredValue asked of `or` in the first column
// and rest in the others. Alternatives are tried in order, so each is asked
// over the rows and the alternatives before it.
func (c *checker) uncoveredAlternative(tys []Type, rows [][]ast.Node, or *ast.OrPattern, rest []ast.Node, reached *patternReach) ([]string, bool) {
	var first []string
	rows = rows[:len(rows):len(rows)]
	for _, alt := range or.Alternatives {
		row := append([]ast.Node{alt}, rest...)
		w, missing := c.uncoveredValue(tys, rows, row, reached)
		if reached.everyAlternative() {
			reached.alternatives[alt] = reached.alternatives[alt] || missing
		}
		if !missing {
			continue
		}
		if first == nil {
			first = w
			if !reached.everyAlternative() {
				break
			}
		}
		rows = append(rows, row)
	}
	return first, first != nil
}

// askedPattern is p, a pattern uncoveredValue is asked of over a column of
// type t, without its `as` names and the subtypes it names: `Even(p)`
// matches no value `p` does not, so when nothing is left for `p` nothing is
// for `Even(p)`.
func (c *checker) askedPattern(t Type, p ast.Node) ast.Node {
	for {
		p = ast.WithoutAs(p)
		if _, named := c.columnSubtypePattern(p, t); !named {
			return p
		}
		p = subtypePatternPayload(p)
	}
}

// namedCtors returns the constructors of ctors that p names, none for a
// catch-all.
func (c *checker) namedCtors(t Type, ctors []patCtor, p ast.Node) []patCtor {
	if isCatchAllPattern(p) {
		return nil
	}
	var named []patCtor
	for _, ctor := range ctors {
		if _, ok := c.specializePattern(t, ctor, p); ok {
			named = append(named, ctor)
		}
	}
	return named
}

// columnNames reports whether some pattern of column names ctor.
func (c *checker) columnNames(t Type, ctor patCtor, column []ast.Node) bool {
	for _, p := range column {
		if isCatchAllPattern(p) {
			continue
		}
		if _, ok := c.specializePattern(t, ctor, p); ok {
			return true
		}
	}
	return false
}

// firstColumn returns rows with each first pattern, over a column of type
// t, as the matrix reads it. An `as` name never changes what its pattern
// matches, a row whose first pattern is an `or` is one row per alternative,
// and a subtype's pattern that tests nothing is the pattern it holds
// (withoutSubtypeNameColumn), which may be any of the three again.
func (c *checker) firstColumn(t Type, rows [][]ast.Node) [][]ast.Node {
	for {
		rows = withoutAsColumn(expandOrColumn(rows))
		seen, changed := c.withoutSubtypeNameColumn(t, rows)
		if !changed {
			return rows
		}
		rows = seen
	}
}

// withoutSubtypeNameColumn returns rows with each first pattern that names
// a subtype and tests nothing, `Port(p)` over a column of type Port or of a
// subtype below it, replaced by `p`, and `Short[a, ..]` over a Short by
// `[a, ..]` (subtypePatternPayload): the pattern always matches, and
// matches `p` against the same value at the same type (checkSubtypePattern),
// so it covers what `p` covers in this column. changed reports whether a
// row was replaced.
func (c *checker) withoutSubtypeNameColumn(t Type, rows [][]ast.Node) (out [][]ast.Node, changed bool) {
	if subtypeOf(t) == nil {
		// Only a value of a subtype is one already.
		return rows, false
	}
	out = rows
	for i, r := range rows {
		if sp, named := c.columnSubtypePattern(r[0], t); !named || sp.Tests {
			continue
		}
		if !changed {
			out = append([][]ast.Node{}, rows...)
			changed = true
		}
		out[i] = append([]ast.Node{subtypePatternPayload(r[0])}, r[1:]...)
	}
	return out, changed
}

// expandOrColumn returns rows with each row whose first pattern is an `or`
// pattern replaced by one row per alternative (orAlternatives), copying
// only when some row changes.
func expandOrColumn(rows [][]ast.Node) [][]ast.Node {
	var out [][]ast.Node
	for i, r := range rows {
		alts := orAlternatives(r[0])
		if len(alts) == 1 && alts[0] == r[0] {
			if out != nil {
				out = append(out, r)
			}
			continue
		}
		if out == nil {
			out = append(make([][]ast.Node, 0, len(rows)+len(alts)), rows[:i]...)
		}
		for _, alt := range alts {
			out = append(out, append([]ast.Node{alt}, r[1:]...))
		}
	}
	if out == nil {
		return rows
	}
	return out
}

// withoutAsColumn returns rows with each first pattern seen through its
// `as` names (ast.WithoutAs), copying only the rows that change.
func withoutAsColumn(rows [][]ast.Node) [][]ast.Node {
	var out [][]ast.Node
	for i, r := range rows {
		inner := ast.WithoutAs(r[0])
		if inner == r[0] {
			if out != nil {
				out[i] = r
			}
			continue
		}
		if out == nil {
			out = make([][]ast.Node, len(rows))
			copy(out, rows[:i])
		}
		out[i] = append([]ast.Node{inner}, r[1:]...)
	}
	if out == nil {
		return rows
	}
	return out
}

// coversColumn reports whether p, in a column of type value whose base t has
// the constructors ctors, matches every value: a catch-all, or `Unit` over a
// Unit. A pattern that tests a subtype's rules (patternTestsSubtype) covers
// only the values that pass. A pattern that fits neither a constructor nor,
// with no ctors, a type of open values is a type error checkPattern reports,
// or stands over a type not known, and covers only when lenient.
func (c *checker) coversColumn(value, t Type, ctors []patCtor, p ast.Node, lenient bool) bool {
	if isCatchAllPattern(p) || t == TypeUnit && IsUnitPattern(p) {
		return true
	}
	if !lenient || c.patternTestsSubtype(p, value) {
		return false
	}
	if len(ctors) == 0 {
		return !isUnenumerableConstraint(t, p)
	}
	return !constrainedRest(p) && len(c.namedCtors(t, ctors, p)) == 0
}

// literalCovers reports whether p matches every value asked does, where both
// test a value of the type t against a literal: two number or codepoint
// literals of one value, two equal strings, or a string prefix before a
// string or a longer prefix that starts with it.
func literalCovers(t Type, p, asked ast.Node) bool {
	if want, prefix, ok := stringTest(p); ok {
		text, longer, ok := stringTest(asked)
		if !ok {
			return false
		}
		if prefix {
			return strings.HasPrefix(text, want)
		}
		return !longer && text == want
	}
	if want, ok := p.(*ast.CodepointLit); ok {
		cp, ok := asked.(*ast.CodepointLit)
		return ok && cp.Value == want.Value
	}
	fam := familyOfBase(t)
	if t == TypeByte {
		fam = intFamily
	}
	if fam == nil {
		return false
	}
	want, ok := literalRange(p, fam)
	if !ok || !want.known {
		return false
	}
	got, ok := literalRange(asked, fam)
	return ok && got.known && within(got, want)
}

// stringTest reads a string literal pattern, or a string prefix pattern, as
// its text and whether it is a prefix.
func stringTest(p ast.Node) (text string, prefix, ok bool) {
	switch v := p.(type) {
	case *ast.StringLit:
		return v.Value, false, true
	case *ast.Binary:
		if lit, isLit := v.Left.(*ast.StringLit); isLit {
			return lit.Value, true, true
		}
	}
	return "", false, false
}

// isCatchAllPattern reports whether p matches every value at any type.
func isCatchAllPattern(p ast.Node) bool {
	switch ast.WithoutAs(p).(type) {
	case nil, *ast.WildcardPattern, *ast.IdentPattern:
		return true
	}
	return false
}

// isUnenumerableConstraint reports whether p tests a value of a type with no
// finite constructor set: a literal, a string prefix, or a map pattern (which
// fails when a key it names is absent).
func isUnenumerableConstraint(t Type, p ast.Node) bool {
	switch v := p.(type) {
	case *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.PercentLit, *ast.StringLit, *ast.CodepointLit, *ast.Binary:
		return true
	case *ast.MapPattern:
		_, isMap := t.(*MapType)
		return isMap && v.TypeName == nil
	case *ast.ListPattern:
		return v.TypeName == nil && isSetType(t)
	}
	return false
}

// patternCtors returns the constructors of t, or nil when t has no finite
// set of them (or is not known). column is the patterns over t, which fix
// how many list lengths need telling apart.
func (c *checker) patternCtors(t Type, column []ast.Node) []patCtor {
	if TypesEqual(t, TypeCodepoint) {
		// Codepoint is a distinct type over Int, but its literals test
		// values it has no finite set of: a literal is a constraint
		// (isUnenumerableConstraint), not its one constructor.
		return nil
	}
	if elem, ok := vectorElemType(t); ok {
		return seqCtors(elem, column, "[")
	}
	if isSetType(t) {
		// A set pattern tests membership, so no set of them covers every
		// set: a Set has no constructors to tell apart.
		return nil
	}
	switch tt := t.(type) {
	case *EnumType:
		if len(tt.Variants) == 0 {
			return nil
		}
		subs := enumTypeArgSubs(tt)
		ctors := make([]patCtor, 0, len(tt.Variants))
		for _, v := range tt.Variants {
			name := v.Name
			payload := variantPayloadType(v, subs)
			ctor := patCtor{variant: name}
			switch {
			case payload == nil:
				ctor.render = func([]string) string { return name }
			case variantIsValue(&v, payload):
				// `True`, or an `embeds` of a zero-sized type: written bare.
				ctor.subTypes = []Type{payload}
				ctor.render = func([]string) string { return name }
			case v.DataType == nil:
				ctor.subTypes = []Type{payload}
				ctor.render = func(s []string) string {
					if s[0] == "_" {
						return name + "{..}"
					}
					return name + strings.TrimPrefix(s[0], ".")
				}
			default:
				ctor.subTypes = []Type{payload}
				ctor.render = func(s []string) string { return name + "(" + s[0] + ")" }
			}
			ctors = append(ctors, ctor)
		}
		return ctors
	case *InterfaceType:
		// `self` inside a default bounded by `where self: Distinct<T>` is
		// a distinct type, whose one constructor `self(p)` names.
		inner, ok := c.selfColumnInner(tt, column)
		if !ok {
			return nil
		}
		return []patCtor{{
			variant:  "self",
			subTypes: []Type{inner},
			render: func(s []string) string {
				if s[0] == "_" {
					return "_"
				}
				return "self(" + s[0] + ")"
			},
		}}
	case *DistinctType:
		name := tt.Name
		ctor := patCtor{variant: name}
		if tt.Inner == nil {
			ctor.render = func([]string) string { return name }
		} else {
			ctor.subTypes = []Type{tt.Inner}
			ctor.render = func(s []string) string {
				if s[0] == "_" {
					return "_"
				}
				return name + "(" + s[0] + ")"
			}
		}
		return []patCtor{ctor}
	case *TupleType:
		return []patCtor{{
			subTypes: tt.Elems,
			render: func(s []string) string {
				if allWild(s) {
					return "_"
				}
				return "(" + strings.Join(s, ", ") + ")"
			},
		}}
	case *StructType:
		var subs map[*TypeParam_]Type
		if len(tt.TypeParamDefs) > 0 && len(tt.TypeArgs) == len(tt.TypeParamDefs) {
			subs = make(map[*TypeParam_]Type, len(tt.TypeParamDefs))
			for i, def := range tt.TypeParamDefs {
				subs[def] = tt.TypeArgs[i]
			}
		}
		return []patCtor{structCtor(tt.Name, tt.Fields, subs)}
	case *AnonStructType:
		return []patCtor{structCtor(".", tt.Fields, nil)}
	case *ListType:
		return seqCtors(tt.Elem, column, "[")
	}
	return nil
}

// seqPattern reads a list or vector pattern with no type name as its heads,
// its tails and whether it has a `..`. A rest that is itself a list
// pattern is the elements it names (`[a, ..[b, ..]]` is `[a, b, ..]`, and
// `[..[]]` is `[]`). ok is false for any other pattern, and for a rest
// another pattern constrains (constrainedRest).
func seqPattern(p ast.Node) (heads, tails []ast.Node, spread, ok bool) {
	v, isList := p.(*ast.ListPattern)
	if !isList || v.TypeName != nil {
		return nil, nil, false, false
	}
	rest := ast.WithoutAs(v.Rest())
	if rest == nil || isCatchAllPattern(rest) {
		return v.Heads, v.Tails, v.TailSpread != nil, true
	}
	if len(v.Tails) > 0 {
		return nil, nil, false, false
	}
	h, t, s, ok := seqPattern(rest)
	if !ok {
		return nil, nil, false, false
	}
	return append(append([]ast.Node{}, v.Heads...), h...), t, s, true
}

// constrainedRest reports whether p is a list or vector pattern whose rest
// is a pattern seqPattern cannot read as elements (`[a, ..(xs or ys)]`): it
// tests the rest, so it covers no length class, and is no catch-all.
func constrainedRest(p ast.Node) bool {
	v, isList := p.(*ast.ListPattern)
	if !isList || v.TypeName != nil {
		return false
	}
	_, _, _, ok := seqPattern(p)
	return !ok
}

// seqCtors is a list's or a vector's constructors by length: lengths 0
// through M-1 exactly, and M or more, where M is the shortest length from
// which no pattern in column tells lengths apart. The open class exposes M
// elements: the last T, T the most tails a pattern with a `..` names, and
// the M-T before them at the front. Every length from M on has those M
// distinct positions, so `[1, .., 3]` is tested against them as `[1, 3]` is
// against length 2. open is the bracket a missing pattern is written with,
// `[`.
func seqCtors(elem Type, column []ast.Node, open string) []patCtor {
	seen := false
	exact, heads, tails := -1, 0, 0
	for _, p := range column {
		h, t, spread, ok := seqPattern(p)
		if !ok {
			continue
		}
		seen = true
		if !spread {
			exact = max(exact, len(h))
			continue
		}
		heads = max(heads, len(h))
		tails = max(tails, len(t))
	}
	if !seen {
		return nil
	}
	longest := max(exact+1, heads+tails)
	elems := func(n int) []Type {
		ts := make([]Type, n)
		for i := range ts {
			ts[i] = elem
		}
		return ts
	}
	ctors := make([]patCtor, 0, longest+1)
	for n := 0; n < longest; n++ {
		ctors = append(ctors, patCtor{
			listLen:  n,
			subTypes: elems(n),
			render: func(s []string) string {
				return open + strings.Join(s, ", ") + "]"
			},
		})
	}
	front := longest - tails
	ctors = append(ctors, patCtor{
		listLen:  longest,
		listOpen: true,
		listTail: tails,
		subTypes: elems(longest),
		render: func(s []string) string {
			parts := append(append(append([]string{}, s[:front]...), ".."), s[front:]...)
			return open + strings.Join(parts, ", ") + "]"
		},
	})
	return ctors
}

// specializeSeq lines a list or vector pattern's elements up with the
// positions of ctor's length class. A pattern with a `..` matches every
// length from its element count on, its heads at the front and its tails at
// the end; an exact-length pattern matches its own length only. In the open
// class the heads take the first exposed positions and the tails the last
// listTail.
func specializeSeq(ctor patCtor, p ast.Node) ([]ast.Node, bool) {
	heads, tails, spread, ok := seqPattern(p)
	if !ok {
		return nil, false
	}
	args := make([]ast.Node, ctor.listLen)
	if !spread {
		if len(heads) != ctor.listLen || ctor.listOpen {
			return nil, false
		}
		copy(args, heads)
		return args, true
	}
	if len(heads)+len(tails) > ctor.listLen {
		return nil, false
	}
	if ctor.listOpen && (len(heads) > ctor.listLen-ctor.listTail || len(tails) > ctor.listTail) {
		return nil, false
	}
	copy(args, heads)
	copy(args[ctor.listLen-len(tails):], tails)
	return args, true
}

// structCtor is the one constructor of a struct type with the given fields.
func structCtor(name string, fields []FieldDef, subs map[*TypeParam_]Type) patCtor {
	types := make([]Type, len(fields))
	for i, f := range fields {
		types[i] = f.Type
		if subs != nil && f.Type != nil {
			types[i] = Substitute(f.Type, subs)
		}
	}
	return patCtor{
		subTypes: types,
		render: func(s []string) string {
			if allWild(s) {
				return "_"
			}
			var parts []string
			for i, w := range s {
				if w != "_" {
					parts = append(parts, fields[i].Name+": "+w)
				}
			}
			if len(parts) < len(fields) {
				parts = append(parts, "..")
			}
			return name + "{" + strings.Join(parts, ", ") + "}"
		},
	}
}

func allWild(s []string) bool {
	for _, w := range s {
		if w != "_" {
			return false
		}
	}
	return true
}

// variantPayloadType is the type a pattern on variant v matches its payload
// against, with the enum's type arguments substituted: the declared payload,
// an anonymous struct of a struct variant's fields, or nil for a bare variant.
func variantPayloadType(v VariantDef, subs map[*TypeParam_]Type) Type {
	switch {
	case v.DataType != nil:
		if subs != nil {
			return Substitute(v.DataType, subs)
		}
		return v.DataType
	case len(v.Fields) > 0:
		fields := make([]FieldDef, len(v.Fields))
		for i, f := range v.Fields {
			fields[i] = f
			if subs != nil && f.Type != nil {
				fields[i].Type = Substitute(f.Type, subs)
			}
		}
		return &AnonStructType{Fields: fields}
	}
	return nil
}

// specializePattern returns the component patterns p matches ctor's
// components against, when p matches values built by ctor. A catch-all
// matches every constructor with catch-all components.
func (c *checker) specializePattern(t Type, ctor patCtor, p ast.Node) ([]ast.Node, bool) {
	coverageWork.add(1)
	if isCatchAllPattern(p) {
		return make([]ast.Node, len(ctor.subTypes)), true
	}
	if c.patternTestsSubtype(p, t) {
		// A subtype's pattern that tests its rules is no constructor, and
		// one that tests nothing is its payload by now (firstColumn).
		return nil, false
	}
	if isVectorType(t) {
		return specializeSeq(ctor, p)
	}
	switch tt := t.(type) {
	case *InterfaceType:
		v, ok := p.(*ast.EnumPattern)
		if !ok || ctor.variant != "self" {
			return nil, false
		}
		if _, isSelf := v.Variant.(*ast.SelfType); !isSelf {
			return nil, false
		}
		return []ast.Node{payloadOfVariantPattern(v)}, true
	case *EnumType:
		payload, ok := c.variantPatternPayload(p, ctor.variant)
		if !ok {
			return nil, false
		}
		if len(ctor.subTypes) == 0 {
			return nil, true
		}
		return []ast.Node{payload}, true
	case *DistinctType:
		var inner ast.Node
		switch v := p.(type) {
		case *ast.EnumPattern:
			// `JobId(n)` over a JobId takes the value apart.
			if !c.patternMayNameDistinct(v.Variant, tt) {
				return nil, false
			}
			inner = payloadOfVariantPattern(v)
		case *ast.ListPattern:
			stripped := *v
			stripped.TypeName = nil
			inner = &stripped
		case *ast.MapPattern:
			stripped := *v
			stripped.TypeName = nil
			inner = &stripped
		case *ast.StructPattern:
			// `Admin{name:, ..}` over a `type Admin User`.
			stripped := *v
			stripped.TypeName = nil
			inner = &stripped
		default:
			return nil, false
		}
		if len(ctor.subTypes) == 0 {
			return nil, true
		}
		return []ast.Node{inner}, true
	case *TupleType:
		tp, ok := p.(*ast.TuplePattern)
		if !ok || len(tp.Patterns) != len(tt.Elems) {
			return nil, false
		}
		return append([]ast.Node{}, tp.Patterns...), true
	case *StructType:
		return structPatternFields(p, tt.Fields)
	case *AnonStructType:
		return structPatternFields(p, tt.Fields)
	case *ListType:
		return specializeSeq(ctor, p)
	}
	return nil, false
}

// structPatternFields lines a struct pattern's field patterns up with the
// declared fields; a field the pattern leaves out, or binds by name, is a
// catch-all.
func structPatternFields(p ast.Node, fields []FieldDef) ([]ast.Node, bool) {
	sp, ok := p.(*ast.StructPattern)
	if !ok {
		return nil, false
	}
	args := make([]ast.Node, len(fields))
	for _, f := range sp.Fields {
		for i, fd := range fields {
			if fd.Name == f.Name {
				args[i] = f.Pattern
				break
			}
		}
	}
	return args, true
}

// IsUnitPattern reports whether p is the constant pattern `Unit`, which
// matches the one value of type Unit. The parser reads it as a bare variant
// pattern; the name is reserved, so it means nothing else.
func IsUnitPattern(p ast.Node) bool {
	ep, ok := p.(*ast.EnumPattern)
	if !ok || ep.Payload != nil || ep.Binding != "" {
		return false
	}
	st, ok := ep.Variant.(*ast.SimpleType)
	return ok && st.Name == "Unit"
}
