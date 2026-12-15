package vmhost

import (
	"fmt"
	"math/rand"
	"regexp"
	"strings"

	"github.com/nomi-language/nomi/internal/format"
)

// A generator of well-typed programs, for the rule that a program the front
// end accepts lowers (lowering_fuzz_test.go). Byte-level mutation of the
// seeds mostly produces parse errors; these programs instead recombine
// constructs the checker accepts, type-directed so that most of them check:
// the same value reached through user generic functions at new type
// arguments, lambdas, named functions, nested functions and constructors
// as callbacks, pipes and `then` stages, blocks, `if` and `case`, `?`, and
// values wrapped in Some, Ok, tuples, lists, a
// generic struct, a generic enum and a distinct type, and functions held in
// tuples and boxes and called through the field chain that reads them. A
// program's types sit at file level or inside the body that uses them, and
// statement blocks, some nested, declare types of their own, among them
// distinct types over Decimal, Bytes, Regex, Unit and containers of them
// (leafDistinctBlock), store concrete values where Display's existential
// is expected (erasedBlock), or iterate over sources and hold function
// values in containers (iterBlock). The body is a `fn main` or a test.
//
// The generator stays clear of the shapes knownLoweringGaps lists, each at
// the line that avoids it, so every decline it produces is a new cause. When
// a gap is fixed its reproducer fails TestKnownLoweringGaps; remove the entry
// and the avoidance together.
//
// Program i is built from rand seed i, so a name (`gen/017`) always means the
// same program.

// gt is a generated value's type.
type gt struct {
	k    string // Int, String, Bool, Float, List, Option, Result, Tuple, Box, Opt, Meters, Shape, Fn
	args []*gt
}

func (t *gt) String() string {
	switch t.k {
	case "List", "Option", "Box", "Opt":
		return t.k + "<" + t.args[0].String() + ">"
	case "Result":
		return "Result<" + t.args[0].String() + ", String>"
	case "Tuple":
		return "(" + t.args[0].String() + ", " + t.args[1].String() + ")"
	case "Fn":
		return "(" + t.args[0].String() + ") -> " + t.args[1].String()
	}
	return t.k
}

func (t *gt) eq(u *gt) bool { return t.String() == u.String() }

var (
	tInt    = &gt{k: "Int"}
	tString = &gt{k: "String"}
	tBool   = &gt{k: "Bool"}
	tFloat  = &gt{k: "Float"}
	tMeters = &gt{k: "Meters"}
	tShape  = &gt{k: "Shape"}
)

func of(k string, args ...*gt) *gt { return &gt{k: k, args: args} }

// hasFn reports whether t holds a function type anywhere: `==` and the
// `same` helper take no function.
func hasFn(ts ...*gt) bool {
	for _, t := range ts {
		if t.k == "Fn" || hasFn(t.args...) {
			return true
		}
	}
	return false
}

type gvar struct {
	name string
	t    *gt
}

// gen builds one program.
type gen struct {
	r *rand.Rand
	// aux draws the choices added after the generator's shapes settled
	// (holdFn), so that adding them left every program's other choices,
	// and so the population TestFrontEndAcceptsSoItLowers checks, as they
	// were.
	aux *rand.Rand
	// div draws the blocks divergingBlock writes, and dn names their
	// bindings apart, so the rest of each program is the one it was
	// without them.
	div *rand.Rand
	// rec draws the statements recursiveBlock writes, so the rest of each
	// program is the one it was without them.
	rec *rand.Rand
	// wrap draws the blocks leafDistinctBlock writes, and wn names their
	// types apart, so the rest of each program is the one it was without
	// them.
	wrap *rand.Rand
	// dyn draws the blocks erasedBlock writes, and en names their
	// declarations apart, so the rest of each program is the one it was
	// without them.
	dyn *rand.Rand
	en  int
	// fix draws the blocks fixedKindBlock writes, and fn names their
	// declarations apart, so the rest of each program is the one it was
	// without them.
	fix *rand.Rand
	fn  int
	// itr draws the blocks iterBlock writes, and itn names their
	// bindings apart, so the rest of each program is the one it was
	// without them.
	itr *rand.Rand
	itn int
	// call draws the blocks callBlock writes, and cn names their
	// declarations apart, so the rest of each program is the one it was
	// without them.
	call    *rand.Rand
	cn      int
	wn      int
	dn      int
	n       int
	blocks  int      // statement blocks' declared types, named apart
	helpers []string // named callback functions
	// local declares the program's non-generic types, its named
	// callbacks, the generic helpers it uses and two generic types of its
	// own (genLocalGenericTypes) inside the body that uses them. Box and
	// Opt, which the helpers and the file-level derives name, stay at file
	// level.
	local bool
	// pat draws the blocks patternBlock writes, and pn names their
	// declarations apart, so the rest of each program is the one it was
	// without them.
	pat *rand.Rand
	pn  int
	// hold draws the blocks holdBlock writes, and hn names their
	// declarations apart, so the rest of each program is the one it was
	// without them.
	hold *rand.Rand
	hn   int
	// dfr draws the blocks deferBlock writes (a `defer` in a lambda or a loop
	// callback, an `equal` recursing into fields of its own type), and fdn
	// names their declarations apart, so the rest of each program is the one
	// it was without them.
	dfr *rand.Rand
	fdn int
	// leave draws the blocks leaveBlock writes, and ln names their
	// declarations apart, so the rest of each program is the one it was
	// without them.
	leave *rand.Rand
	ln    int
}

func (g *gen) fresh(prefix string) string {
	g.n++
	return fmt.Sprintf("%s%d", prefix, g.n)
}

func (g *gen) chance(p float64) bool { return g.r.Float64() < p }

func (g *gen) pick(opts []func() string) string { return opts[g.r.Intn(len(opts))]() }

func (g *gen) typ(depth int) *gt {
	scalars := []*gt{tInt, tInt, tString, tString, tBool, tFloat, tMeters, tShape}
	if depth <= 0 || g.chance(0.45) {
		return scalars[g.r.Intn(len(scalars))]
	}
	switch g.r.Intn(7) {
	case 0:
		return of("List", g.typ(depth-1))
	case 1:
		return of("Option", g.typ(depth-1))
	case 2:
		return of("Result", g.typ(depth-1))
	case 3:
		return of("Tuple", g.typ(depth-1), g.typ(depth-1))
	case 4:
		return of("Box", g.typ(depth-1))
	case 5:
		return of("Opt", g.typ(depth-1))
	}
	return of("Fn", g.typ(depth-1), g.typ(depth-1))
}

// equatable reports whether `==` and the `same` helper take t. The derives
// are declared at file level only.
func (g *gen) equatable(t *gt) bool {
	switch t.k {
	case "Int", "String", "Bool", "Float":
		return true
	case "Shape":
		return !g.local
	case "List", "Option", "Result":
		return g.equatable(t.args[0])
	case "Box", "Opt":
		return g.equatable(t.args[0])
	case "Tuple":
		return g.equatable(t.args[0]) && g.equatable(t.args[1])
	}
	return false
}

// displayable reports whether t implements Display.
func (g *gen) displayable(t *gt) bool {
	switch t.k {
	case "Int", "String", "Bool", "Float":
		return true
	case "Box":
		return g.displayable(t.args[0])
	}
	return false
}

func (g *gen) displayType() *gt {
	for {
		if t := g.typ(1); g.displayable(t) {
			return t
		}
	}
}

func (g *gen) eqType() *gt {
	for {
		if t := g.typ(1); g.equatable(t) && !hasFn(t) {
			return t
		}
	}
}

func (g *gen) boolLit() string {
	if g.chance(0.5) {
		return "True"
	}
	return "False"
}

// pipeHead parenthesizes a lambda that heads a pipe, whose body would
// otherwise take the pipe in.
func pipeHead(e string) string {
	if strings.HasPrefix(e, "fn ") {
		return "(" + e + ")"
	}
	return e
}

var simpleTerm = regexp.MustCompile(`^[A-Za-z0-9_."]+$`)

// paren wraps a generated expression that is not a simple term, for an
// operand or a receiver.
func paren(e string) string {
	if simpleTerm.MatchString(e) {
		return e
	}
	return "(" + e + ")"
}

var identRe = regexp.MustCompile(`[A-Za-z_][A-Za-z0-9_]*\??`)

func uses(body, name string) bool {
	for _, w := range identRe.FindAllString(body, -1) {
		if w == name {
			return true
		}
	}
	return false
}

// leaf is a literal of t, or a variable of t in scope.
func (g *gen) leaf(t *gt, sc []gvar) string {
	var match []gvar
	for _, v := range sc {
		if v.t.eq(t) {
			match = append(match, v)
		}
	}
	if len(match) > 0 && g.chance(0.6) {
		return match[g.r.Intn(len(match))].name
	}
	switch t.k {
	case "Int":
		return fmt.Sprint(g.r.Intn(100))
	case "String":
		return fmt.Sprintf("%q", []string{"a", "bc", "", "xyz"}[g.r.Intn(4)])
	case "Bool":
		return g.boolLit()
	case "Float":
		return fmt.Sprintf("%d.5", g.r.Intn(10))
	case "Meters":
		return fmt.Sprintf("Meters(%d)", g.r.Intn(100))
	case "Shape":
		switch g.r.Intn(3) {
		case 0:
			return "Shape.Dot"
		case 1:
			return fmt.Sprintf("Shape.Circle(%d)", g.r.Intn(10))
		}
		return fmt.Sprintf("Shape.Square(%d)", g.r.Intn(10))
	case "List":
		return g.sortedStd(t.args[0], "["+g.leaf(t.args[0], sc)+"]")
	case "Option":
		return "Some(" + g.leaf(t.args[0], sc) + ")"
	case "Result":
		return g.okOf(t.args[0], g.leaf(t.args[0], sc))
	case "Tuple":
		return "(" + g.leaf(t.args[0], sc) + ", " + g.leaf(t.args[1], sc) + ")"
	case "Box":
		return "Box{v: " + g.leaf(t.args[0], sc) + "}"
	case "Opt":
		return "Opt.Has(" + g.leaf(t.args[0], sc) + ")"
	case "Fn":
		// A lambda standing where no function type is expected has its
		// parameter typed: the checker rejects an untyped one there
		// (`cannot infer type for parameter`).
		return g.callback(t.args[0], t.args[1], 0, sc, true)
	}
	panic("leaf: " + t.String())
}

// okOf is `Ok(e)` for a Result<t, String>: through the `ok` helper, with a
// turbofish, or bare, which leaves the error type to whatever the line
// fixes, and to nothing where no value of it is made.
func (g *gen) okOf(t *gt, e string) string {
	switch g.r.Intn(3) {
	case 0:
		return "ok(" + e + ")"
	case 1:
		return "Ok(" + e + ")"
	}
	return "Ok<" + t.String() + ", String>(" + e + ")"
}

// use is an expression of t that reads v, so that a parameter or a binding
// the generator introduced is never unused.
func (g *gen) use(t *gt, v gvar, depth int, sc []gvar) string {
	d := depth - 1
	var opts []func() string
	add := func(fs ...func() string) { opts = append(opts, fs...) }
	n := v.name
	if v.t.eq(t) {
		add(func() string { return n }, func() string { return n },
			func() string { return "ident(" + n + ")" },
			func() string { return n + " |> ident()" })
	}
	switch {
	case t.k == "String" && g.displayable(v.t):
		add(func() string { return "show(" + n + ")" },
			func() string { return `"<${` + n + `}>"` },
			func() string { return "Display.to_string(" + n + ")" })
	case t.k == "Bool" && g.equatable(v.t) && !hasFn(v.t):
		add(func() string { return n + " == " + n },
			func() string { return "same?(" + n + ", " + n + ")" })
	case t.k == "Int" && v.t.k == "List":
		add(func() string { return "Iter.count(" + n + ")" },
			func() string { return n + " |> Iter.count()" })
	case t.k == "Int" && v.t.k == "Meters":
		add(func() string { return "case " + n + "\nMeters(k) -> k\nend" },
			func() string { return "begin\nMeters(n) = " + n + "\nn\nend" })
	case t.k == "Int" && v.t.k == "Shape":
		add(func() string {
			if g.aux.Intn(2) == 0 {
				// An `or` pattern: one arm for both payload variants.
				return "case " + n + "\n.Circle(r) or .Square(r) when r > 2 -> r\n.Circle(_) or .Square(_) or .Dot -> 0\nend"
			}
			return "case " + n + "\n.Circle(r) -> r\n.Square(s) -> s * s\n.Dot -> 0\nend"
		})
	case t.k == "Bool" && v.t.k == "Option":
		add(func() string { return "Option.some?(" + n + ")" })
	case t.k == "Bool" && v.t.k == "Result":
		add(func() string { return "Result.ok?(" + n + ")" })
	}
	switch v.t.k {
	case "Tuple":
		if v.t.args[0].eq(t) {
			add(func() string { return n + ".first" },
				func() string {
					as, read := g.asWhole()
					return "begin\n(a, _)" + as + " = " + n + "\n" + read + "a\nend"
				})
		}
		if v.t.args[1].eq(t) {
			add(func() string { return n + ".second" })
		}
	case "Box":
		if v.t.args[0].eq(t) {
			add(func() string { return n + ".v" },
				func() string {
					as, read := g.asWhole()
					return "begin\n{v:}" + as + " = " + n + "\n" + read + "v\nend"
				})
			add(func() string { return "unbox(" + n + ")" })
		}
	case "Option":
		if v.t.args[0].eq(t) {
			add(func() string {
				some := "Some(x) -> x"
				if g.aux.Intn(2) == 0 {
					some = "Some(x) as whole -> Option.with_default(whole, x)"
				}
				return "case " + n + "\n" + some + "\nNone -> " + g.expr(t, d, sc) + "\nend"
			},
				func() string { return "Option.with_default(" + n + ", " + g.expr(t, d, sc) + ")" })
		}
	case "Result":
		if v.t.args[0].eq(t) {
			add(func() string {
				ok := "Ok(x) -> x"
				if g.aux.Intn(2) == 0 {
					ok = "Ok(x) as whole -> Result.with_default(whole, x)"
				}
				return "case " + n + "\n" + ok + "\nErr(_) -> " + g.expr(t, d, sc) + "\nend"
			},
				func() string { return "Result.with_default(" + n + ", " + g.expr(t, d, sc) + ")" })
		}
	case "Opt":
		if v.t.args[0].eq(t) {
			add(func() string { return "case " + n + "\n.Has(x) -> x\n.Nothing -> " + g.expr(t, d, sc) + "\nend" })
		}
	case "List":
		if v.t.args[0].eq(t) {
			add(func() string { return "first_or(" + n + ", " + g.expr(t, d, sc) + ")" },
				func() string {
					init := g.expr(t, d, sc)
					return "Iter.reduce(" + n + ", " + init + ", fn acc, x -> pick(" + g.boolLit() + ", acc, x))"
				})
		}
	case "Fn":
		if v.t.args[1].eq(t) {
			u := v.t.args[0]
			add(func() string { return n + "(" + g.expr(u, d, sc) + ")" },
				func() string { return "apply(" + g.expr(u, d, sc) + ", " + n + ")" },
				func() string { return pipeHead(g.expr(u, d, sc)) + " |> " + n + "()" })
		}
	}
	// A call through a function the value holds, read by a field chain
	// (`n.first(x)`, `n.v.second(x)`, `n.second.first(x)`) rather than bound first.
	for _, p := range fnPaths(v.t, n, 3) {
		if p.t.args[1].eq(t) {
			p := p
			add(func() string { return p.chain + "(" + g.expr(p.t.args[0], d, sc) + ")" })
		}
	}
	if len(opts) == 0 || g.chance(0.1) {
		return "begin\n_ = " + n + "\n" + g.expr(t, d, sc) + "\nend"
	}
	return g.pick(opts)
}

// asWhole is, one time in two, ` as whole` for a destructuring pattern to
// end with, and the statement that then reads the name; otherwise nothing. It
// draws from g.aux.
func (g *gen) asWhole() (as, read string) {
	if g.aux.Intn(2) != 0 {
		return "", ""
	}
	return " as whole", "_ = whole\n"
}

// tapStage is, one time in two, a `tap` stage to end a pipeline with: one
// that shows the piped value, one that discards it, or one with an empty
// body (where a layout variant can put a comment). Otherwise nothing. It
// draws from g.aux, and names its parameter apart from g.fresh's names, so
// the program around it is the one it would be without the stage.
func (g *gen) tapStage() string {
	switch g.aux.Intn(6) {
	case 0:
		return "\n|> tap fn tapped -> io.inspect(tapped)"
	case 1:
		return "\n|> tap fn tapped ->\n_ = tapped\nend"
	case 2:
		return "\n|> tap fn _ -> end"
	}
	return ""
}

// holdFn wraps the function expression cb, of type ft, in one to three
// tuples and boxes. It draws from g.aux, so the program around it is the
// one it would be without the wrapping. A generic function named as a value
// is called from a typed lambda, since nothing gives it a function type
// inside a literal.
func (g *gen) holdFn(cb string, ft *gt) (string, *gt) {
	switch cb {
	case "ident", "wrap", "box", "show", "Some", "Opt.Has", "tally", "Iter.count", "Iter.first":
		cb = "fn y: " + ft.args[0].String() + " -> " + cb + "(y)"
	}
	holder, ht := cb, ft
	for i := 1 + g.aux.Intn(3); i > 0; i-- {
		n := fmt.Sprint(g.aux.Intn(10))
		switch g.aux.Intn(3) {
		case 0:
			holder, ht = "("+holder+", "+n+")", of("Tuple", ht, tInt)
		case 1:
			holder, ht = "("+n+", "+holder+")", of("Tuple", tInt, ht)
		default:
			holder, ht = "Box{v: "+holder+"}", of("Box", ht)
		}
	}
	return holder, ht
}

// stmtBlock is a block in statement position that shows e, of type typ:
// directly, or through a struct, an enum or a distinct type the block
// declares, sometimes with a nested block whose own type holds the outer
// one's. It draws from g.aux.
func (g *gen) stmtBlock(e, typ string, depth int) string {
	g.blocks++
	name := fmt.Sprintf("Local%d", g.blocks)
	var decl, shown string
	switch g.aux.Intn(4) {
	case 0:
		decl, shown = "struct "+name+"\nv: "+typ+"\nend\n", name+"{v: "+e+"}"
	case 1:
		decl, shown = "enum "+name+"\nHas "+typ+"\nEmpty\nend\n", name+".Has("+e+")"
	case 2:
		decl, shown = "type "+name+" "+typ+" end\n", name+"("+e+")"
	default:
		name, shown = typ, e
	}
	out := "begin\n" + decl + "io.inspect(" + shown + ")\n"
	if depth == 0 && g.aux.Intn(3) == 0 {
		out += g.stmtBlock(shown, name, 1)
	}
	return out + "end\n"
}

// fnPath is a field chain from a value to a function it holds.
type fnPath struct {
	chain string
	t     *gt
}

// fnPaths are the chains of tuple items and Box fields, at most depth
// long, from chain (of type t) to a function it holds.
func fnPaths(t *gt, chain string, depth int) []fnPath {
	if depth == 0 {
		return nil
	}
	var out []fnPath
	step := func(field string, et *gt) {
		next := chain + "." + field
		if et.k == "Fn" {
			out = append(out, fnPath{next, et})
		}
		out = append(out, fnPaths(et, next, depth-1)...)
	}
	switch t.k {
	case "Tuple":
		step("first", t.args[0])
		step("second", t.args[1])
	case "Box":
		step("v", t.args[0])
	}
	return out
}

// lambda is `fn x -> body` of type (u) -> t, its parameter read by its body.
func (g *gen) lambda(u, t *gt, depth int, sc []gvar, annotate bool) string {
	x := g.fresh("x")
	body := g.use(t, gvar{x, u}, depth, append(sc, gvar{x, u}))
	if annotate {
		return "fn " + x + ": " + u.String() + " -> " + body
	}
	return "fn " + x + " -> " + body
}

// namedCallback declares a function of type (u) -> t beside the helpers and
// answers its name.
func (g *gen) namedCallback(u, t *gt, depth int) string {
	name := g.fresh("cb")
	if t.k == "Bool" {
		name += "?"
	}
	x := g.fresh("x")
	body := g.use(t, gvar{x, u}, depth, []gvar{{x, u}})
	g.helpers = append(g.helpers, fmt.Sprintf("fn %s(%s: %s) -> %s\n%s\nend", name, x, u, t, body))
	return name
}

// callback is a value of type (u) -> t in argument position.
func (g *gen) callback(u, t *gt, depth int, sc []gvar, annotate bool) string {
	opts := []func() string{
		func() string { return g.lambda(u, t, depth, sc, annotate) },
		func() string { return g.lambda(u, t, depth, sc, annotate) },
		func() string { return g.namedCallback(u, t, depth) },
	}
	if u.eq(t) {
		opts = append(opts,
			func() string { return "ident" },
			func() string {
				x := g.fresh("x")
				return "fn " + x + ": " + u.String() + " -> pick(" + g.boolLit() + ", " + x + ", " + g.expr(t, depth-1, sc) + ")"
			})
	}
	switch {
	case u.eq(tInt) && t.eq(tMeters):
		opts = append(opts, func() string { return "Meters" })
	case u.eq(tInt) && t.eq(tShape):
		opts = append(opts, func() string { return "Shape.Circle" })
	case t.k == "Opt" && t.args[0].eq(u):
		opts = append(opts, func() string { return "Opt.Has" })
	case t.k == "Option" && t.args[0].eq(u):
		opts = append(opts, func() string { return "Some" })
	case t.k == "List" && t.args[0].eq(u):
		opts = append(opts, func() string { return "wrap" })
	case t.k == "Box" && t.args[0].eq(u):
		opts = append(opts, func() string { return "box" })
	case t.k == "String" && g.displayable(u):
		opts = append(opts, func() string { return "show" })
	case u.k == "List" && t.eq(tInt):
		// A function over the wider `Iter<T>` where a `(List<T>) -> Int`
		// is expected.
		opts = append(opts, func() string { return "tally" }, func() string { return "Iter.count" })
	case u.k == "List" && t.k == "Option" && t.args[0].eq(u.args[0]):
		opts = append(opts, func() string { return "Iter.first" })
	}
	for _, v := range sc {
		if v.t.k == "Fn" && v.t.args[0].eq(u) && v.t.args[1].eq(t) {
			name := v.name
			opts = append(opts, func() string { return name })
		}
	}
	return g.pick(opts)
}

// expr is an expression of type t.
func (g *gen) expr(t *gt, depth int, sc []gvar) string {
	if depth <= 0 || g.chance(0.15) {
		return g.leaf(t, sc)
	}
	d := depth - 1
	other := func() *gt { return g.typ(1) }
	lit := func(t *gt) string { return g.expr(t, d, sc) }
	var forms []func() string
	add := func(fs ...func() string) { forms = append(forms, fs...) }
	add(
		func() string { return "ident(" + g.expr(t, d, sc) + ")" },
		func() string { return pipeHead(g.expr(t, d, sc)) + " |> ident()" + g.tapStage() },
		func() string { return "pick(" + g.boolLit() + ", " + g.expr(t, d, sc) + ", " + g.expr(t, d, sc) + ")" },
		func() string {
			v := gvar{g.fresh("b"), other()}
			if g.chance(0.5) {
				v.t = t
			}
			val := g.expr(v.t, d, sc)
			return "begin\n" + v.name + " = " + val + "\n" + g.use(t, v, d, append(sc, v)) + "\nend"
		},
		func() string {
			return "if " + g.expr(tBool, d, sc) + " then\n" + g.expr(t, d, sc) + "\nelse\n" + g.expr(t, d, sc) + "\nend"
		},
		func() string {
			x := g.fresh("m")
			body := g.use(t, gvar{x, t}, d, append(sc, gvar{x, t}))
			return "case Some(" + g.expr(t, d, sc) + ")\nSome(" + x + ") -> " + body + "\nNone -> " + g.expr(t, d, sc) + "\nend"
		},
	)
	add(func() string {
		x := g.fresh("o")
		body := g.use(t, gvar{x, t}, d, append(sc, gvar{x, t}))
		return "case Opt.Has(" + g.expr(t, d, sc) + ")\n.Has(" + x + ") -> " + body + "\n.Nothing -> " + g.expr(t, d, sc) + "\nend"
	})
	if g.local {
		add(
			func() string { return paren("Cell{c: "+lit(t)+"}") + ".c" },
			func() string { return paren("Cell({c: "+lit(t)+"})") + ".c" },
			func() string {
				x := g.fresh("o")
				body := g.use(t, gvar{x, t}, d, append(sc, gvar{x, t}))
				return "case Choice.One(" + g.expr(t, d, sc) + ")\n.One(" + x + ") -> " + body + "\n.Zero -> " + g.expr(t, d, sc) + "\nend"
			},
		)
	}
	add(
		func() string {
			u := other()
			return "apply(" + g.expr(u, d, sc) + ", " + g.callback(u, t, d, sc, false) + ")"
		},
		func() string {
			u := other()
			x := g.fresh("p")
			body := g.use(t, gvar{x, u}, d, append(sc, gvar{x, u}))
			return pipeHead(g.expr(u, d, sc)) + "\n|> then fn " + x + " -> " + body + g.tapStage()
		},
		func() string { return paren("("+lit(t)+", "+lit(g.typ(1))+")") + ".first" },
		func() string { return paren("("+lit(g.typ(1))+", "+lit(t)+")") + ".second" },
		func() string {
			u := other()
			f := g.fresh("f")
			ft := of("Fn", u, t)
			held := g.aux.Intn(2) == 0
			// A held lambda's parameter is typed: the annotation on the
			// holder does not reach into a generic struct literal.
			cb := g.callback(u, t, d, sc, held)
			if held {
				// The function held in tuples and boxes, and called
				// through the chain that reads it (`f.v.first(x)`).
				holder, ht := g.holdFn(cb, ft)
				paths := fnPaths(ht, f, 4)
				return "begin\n" + f + ": " + ht.String() + " = " + holder + "\n" + paths[len(paths)-1].chain + "(" + g.expr(u, d, sc) + ")\nend"
			}
			return "begin\n" + f + ": " + ft.String() + " = " + cb + "\n" + f + "(" + g.expr(u, d, sc) + ")\nend"
		},
		func() string {
			f, x := g.fresh("lam"), g.fresh("x")
			return "begin\n" + f + " = fn " + x + ": " + t.String() + " -> pick(" + g.boolLit() + ", " + x + ", " + g.expr(t, d, sc) + ")\n" + f + "(" + g.expr(t, d, sc) + ")\nend"
		},
	)
	add(
		func() string { return "Option.with_default(Some(" + g.expr(t, d, sc) + "), " + g.expr(t, d, sc) + ")" },
		func() string {
			return "Result.with_default(" + g.okOf(t, g.expr(t, d, sc)) + ", " + g.expr(t, d, sc) + ")"
		},
		func() string { return "Result.with_default(Err(\"no\"), " + g.expr(t, d, sc) + ")" },
		func() string { return "first_or([" + lit(t) + ", " + lit(t) + "], " + g.expr(t, d, sc) + ")" },
		func() string { return "first_or([], " + g.expr(t, d, sc) + ")" },
		func() string { return "first_or(wrap(" + g.expr(t, d, sc) + "), " + g.expr(t, d, sc) + ")" },
		func() string { return paren("Box{v: "+lit(t)+"}") + ".v" },
		func() string {
			u := g.typ(1)
			acc, x := g.fresh("acc"), g.fresh("e")
			sc2 := append(append([]gvar{}, sc...), gvar{acc, t}, gvar{x, u})
			body := g.use(t, gvar{x, u}, d, sc2)
			if !uses(body, acc) {
				acc = "_" + acc
			}
			return "Iter.reduce([" + lit(u) + "], " + lit(t) + ", fn " + acc + ", " + x + " -> " + body + ")"
		},
		func() string {
			u := g.typ(1)
			return "first_or(Iter.map([" + lit(u) + "], " + g.callback(u, t, d, sc, false) + ") |> Iter.to_list(), " + g.expr(t, d, sc) + ")"
		},
		func() string {
			u := g.typ(1)
			return "Option.map(Some(" + g.expr(u, d, sc) + "), " + g.callback(u, t, d, sc, false) + ")\n|> Option.with_default(" + g.expr(t, d, sc) + ")"
		},
	)
	add(func() string { return "unbox(box(" + g.expr(t, d, sc) + "))" })
	// A block that declares a nested fn, in any expression position: a
	// list or tuple element, a struct field, an operand, a lambda or
	// `then` body, a pipe head, an interpolation.
	add(
		func() string {
			u := other()
			f, x := g.fresh("local"), g.fresh("y")
			body := g.use(t, gvar{x, u}, d, append(sc, gvar{x, u}))
			return "begin\nfn " + f + "(" + x + ": " + u.String() + ") -> " + t.String() + "\n" + body + "\nend\n" + f + "(" + g.expr(u, d, sc) + ")\nend"
		},
		func() string {
			f, v := g.fresh("attempt"), g.fresh("t")
			return "begin\nfn " + f + "() -> Result<" + t.String() + ", String>\n" + v + " = try ok(" + g.expr(t, d, sc) + ")\nOk(" + v + ")\nend\n" +
				"case " + f + "()\nOk(r) -> r\nErr(_) -> " + g.expr(t, d, sc) + "\nend\nend"
		},
	)
	switch t.k {
	case "Int":
		add(
			func() string { return paren(lit(tInt)) + " + " + paren(lit(tInt)) },
			func() string {
				ops := []string{"&&&", "|||", "^^^"}
				return paren(lit(tInt)) + " " + ops[g.aux.Intn(len(ops))] + " " + paren(lit(tInt))
			},
			func() string { return "~~~" + paren(lit(tInt)) + " >>> 2 <<< 1" },
			func() string { return "case " + g.expr(tMeters, d, sc) + "\nMeters(k) -> k\nend" },
			func() string { return "Iter.count(" + g.expr(of("List", g.typ(1)), d, sc) + ")" },
			// A callback over a list, where `tally` and `Iter.count` take
			// the wider `Iter<T>`.
			func() string {
				w := of("List", g.typ(1))
				return "apply(" + g.expr(w, d, sc) + ", " + g.callback(w, t, d, sc, false) + ")"
			},
			func() string {
				w := of("List", g.typ(1))
				return "first_or(Iter.map([" + lit(w) + "], " + g.callback(w, t, d, sc, false) + ") |> Iter.to_list(), " + g.expr(t, d, sc) + ")"
			},
		)
		for _, v := range sc {
			if v.t.eq(tShape) {
				v := v
				add(func() string { return g.use(t, v, d, sc) })
			}
		}
	case "String":
		add(
			func() string { return paren(lit(tString)) + " + " + paren(lit(tString)) },
			func() string { u := g.displayType(); return "show(" + g.expr(u, d, sc) + ")" },
			func() string { u := g.displayType(); return "Display.to_string(" + g.expr(u, d, sc) + ")" },
			func() string { u := g.displayType(); return `"[${` + lit(u) + `}]"` },
			func() string {
				u := g.displayType()
				return "String.join(Iter.map([" + lit(u) + "], " + g.callback(u, tString, d, sc, false) + "), \",\")"
			},
		)
	case "Bool":
		add(
			func() string { u := g.eqType(); return paren(lit(u)) + " == " + paren(lit(u)) },
			func() string { u := g.eqType(); return "same?(" + g.expr(u, d, sc) + ", " + g.expr(u, d, sc) + ")" },
			func() string { return "Option.some?(Some(" + g.expr(g.typ(1), d, sc) + "))" },
			func() string {
				u := g.typ(1)
				return "Iter.any_match?([" + lit(u) + "], " + g.callback(u, tBool, d, sc, false) + ")"
			},
			func() string { u := g.eqType(); return "not " + paren(lit(u)) + " == " + paren(lit(u)) },
			func() string {
				u := g.typ(1)
				return "[" + lit(u) + "] |> not Iter.any_match?(" + g.callback(u, tBool, d, sc, false) + ")"
			},
			func() string { return paren(g.expr(tShape, d, sc)) + " is .Circle(_)" },
			func() string { return "not " + paren(g.expr(tShape, d, sc)) + " is (.Square(_) or .Dot)" },
			func() string { u := g.typ(1); return "[" + g.expr(u, d, sc) + "] is [_, ..]" },
			func() string {
				u := g.eqType()
				return paren(g.expr(u, d, sc)) + " in [" + lit(u) + ", " + lit(u) + "]"
			},
			func() string { return "not " + paren(g.expr(tInt, d, sc)) + " in 1..10" },
		)
	case "Meters":
		add(
			func() string { return "Meters(" + g.expr(tInt, d, sc) + ")" },
			func() string { return pipeHead(g.expr(tInt, d, sc)) + " |> Meters()" },
		)
	case "Shape":
		add(func() string { return "Shape.Circle(" + g.expr(tInt, d, sc) + ")" })
	case "List":
		u := t.args[0]
		add(
			func() string { return g.sortedStd(u, "["+lit(u)+", "+lit(u)+"]") },
			func() string { return "wrap(" + g.expr(u, d, sc) + ")" },
		)
		add(
			func() string {
				w := g.typ(1)
				return "Iter.map([" + lit(w) + "], " + g.callback(w, u, d, sc, false) + ") |> Iter.to_list()"
			},
			func() string {
				return "Iter.filter(" + g.expr(t, d, sc) + ", " + g.callback(u, tBool, d, sc, false) + ") |> Iter.to_list()"
			},
		)
	case "Option":
		u := t.args[0]
		add(func() string { return "Some(" + g.expr(u, d, sc) + ")" },
			func() string { return "pick(" + g.boolLit() + ", None, Some(" + g.expr(u, d, sc) + "))" })
	case "Result":
		u := t.args[0]
		add(func() string { return g.okOf(u, g.expr(u, d, sc)) },
			func() string { return "pick(" + g.boolLit() + ", Err(\"bad\"), Ok(" + g.expr(u, d, sc) + "))" })
	case "Tuple":
		add(func() string { return "(" + lit(t.args[0]) + ", " + lit(t.args[1]) + ")" })
	case "Box":
		u := t.args[0]
		add(func() string { return "Box{v: " + lit(u) + "}" },
			func() string { return "Box({v: " + lit(u) + "})" },
			func() string { return "box(" + g.expr(u, d, sc) + ")" })
	case "Opt":
		u := t.args[0]
		add(func() string { return "Opt.Has(" + g.expr(u, d, sc) + ")" },
			func() string { return "pick(" + g.boolLit() + ", Opt.Nothing, Opt.Has(" + g.expr(u, d, sc) + "))" })
	case "Fn":
		add(func() string { return g.callback(t.args[0], t.args[1], d, sc, true) })
	}
	return g.pick(forms)
}

// sortedStd is list, a list of u, sometimes sorted by a std function whose
// `Direction` or `Ordering` argument is a `.Variant` the program never
// imports the enum for: an owner call, a pipe, a defaulted parameter and a
// callback's result. It draws from g.aux.
func (g *gen) sortedStd(u *gt, list string) string {
	if u.k != "Int" && u.k != "String" {
		return list
	}
	dir := []string{".Ascending", ".Descending"}[g.aux.Intn(2)]
	switch g.aux.Intn(6) {
	case 0:
		return "Iter.sort(" + list + ", " + dir + ")"
	case 1:
		return list + " |> Iter.sort(" + dir + ")"
	case 2:
		x := g.fresh("k")
		return "Iter.sort_by(" + list + ", " + dir + ", fn " + x + " -> " + x + ")"
	case 3:
		a, b := g.fresh("a"), g.fresh("b")
		return list + " |> Iter.sort_with(fn " + a + ", " + b + " -> if " + a + " < " + b + " then .Greater else .Less)"
	}
	return list
}

// genGenericTypes are the generic types every generated program declares
// at file level, where the helpers and the derives can name them.
const genGenericTypes = `struct Box<T>
v: T
end

enum Opt<T>
Has T
Nothing
end
`

// genLocalGenericTypes are declared in the body of a program whose types
// are local, and built only there.
const genLocalGenericTypes = `struct Cell<T>
c: T
end

enum Choice<T>
One T
Zero
end
`

// genPlainTypes are declared at file level, or in the body when the
// program's types are local.
const genPlainTypes = `type Meters Int end

enum Shape
Circle Int
Square Int
Dot
end
`

const genDerives = `derive Equatable for Box<T>

derive Display for Box<T>

derive Equatable for Opt<T>
`

// genShapeDerive is declared with Shape at file level.
const genShapeDerive = `derive Equatable for Shape
`

// genHelpers are the generic functions every generated program declares:
// at file level, or, in a program whose types are local, in the body, each
// one the body uses.
const genHelpers = `fn ident<T>(x: T) -> T
x
end

fn pick<T>(c: Bool, a: T, b: T) -> T
if c then a else b
end

fn wrap<T>(x: T) -> List<T>
[x]
end

fn first_or<T>(xs: List<T>, d: T) -> T
Option.with_default(List.first(xs), d)
end

fn apply<T, U>(x: T, f: (T) -> U) -> U
f(x)
end

fn show<T>(x: T) -> String where T: Display
Display.to_string(x)
end

fn tally<T>(xs: Iter<T>) -> Int
Iter.count(xs)
end

fn same?<T>(a: T, b: T) -> Bool where T: Equatable
a == b
end

fn box<T>(x: T) -> Box<T>
Box{v: x}
end

fn unbox<T>(b: Box<T>) -> T
b.v
end

fn ok<T>(x: T) -> Result<T, String>
Ok(x)
end
`

// genRecursiveHelpers are generic functions that call themselves: not in
// tail position, in tail position, mutually, through a lambda, and with a
// lambda whose parameter is a generic instance at the function's own type
// parameter. A program declares the ones it calls (usedRecursiveHelpers), at
// file level, since nested functions cannot call each other mutually. They
// name no other helper, so a program whose helpers are local can still call
// them.
const genRecursiveHelpers = `fn len_of<T>(xs: List<T>) -> Int
case xs
[] -> 0
[_, ..rest] -> 1 + len_of(rest)
end
end

fn count_from<T>(xs: List<T>, acc: Int) -> Int
case xs
[] -> acc
[_, ..rest] -> count_from(rest, acc + 1)
end
end

fn evens<T>(xs: List<T>) -> List<T>
case xs
[] -> []
[x, ..rest] -> [x, ..odds(rest)]
end
end

fn odds<T>(xs: List<T>) -> List<T>
case xs
[] -> []
[_, ..rest] -> evens(rest)
end
end

fn last_or<T>(xs: List<T>, d: T) -> T
case xs
[] -> d
[x, ..rest] -> last_or(rest, x)
end
end

fn drop_all<T>(xs: List<T>) -> Int
case xs
[] -> 0
[_, ..rest] -> Iter.map([rest], fn r -> 1 + drop_all(r)) |> Iter.reduce(0, fn a, b -> a + b)
end
end

fn stack<T>(b: Box<T>, n: Int) -> List<Box<T>>
1..=n |> Iter.reduce([b], fn acc, _ -> [b, ..acc])
end
`

// usedRecursiveHelpers is the genRecursiveHelpers body calls, each followed
// by a blank line: `evens` and `odds` together, since each calls the other.
// A program that calls none declares none, so it stays free of recursion
// and TestRunInputClassifies holds it to the loop-free rule.
func usedRecursiveHelpers(body string) string {
	var out strings.Builder
	for _, h := range strings.Split(strings.TrimSpace(genRecursiveHelpers), "\n\n") {
		name := strings.TrimPrefix(h, "fn ")
		name = name[:strings.IndexByte(name, '<')]
		used := uses(body, name)
		if name == "evens" || name == "odds" {
			used = uses(body, "evens") || uses(body, "odds")
		}
		if used {
			out.WriteString(h + "\n\n")
		}
	}
	return out.String()
}

// recursiveHelperCalled reports whether src calls one of genRecursiveHelpers.
func recursiveHelperCalled(src string) bool {
	for _, h := range strings.Split(strings.TrimSpace(genRecursiveHelpers), "\n\n") {
		name := strings.TrimPrefix(h, "fn ")
		if uses(src, name[:strings.IndexByte(name, '<')]) {
			return true
		}
	}
	return false
}

// recursiveCall is a statement showing one genRecursiveHelpers call over a
// binding the program made: the binding itself when it is a list, and
// otherwise a list of it. It draws from g.rec only, so the program around
// it is the one it would be without it.
func (g *gen) recursiveCall(sc []gvar) string {
	r := g.rec
	v := sc[r.Intn(len(sc))]
	list := "[" + v.name + ", " + v.name + "]"
	if v.t.k == "List" && r.Intn(2) == 0 {
		list = v.name
	}
	var call string
	switch r.Intn(7) {
	case 0:
		call = "len_of(" + list + ")"
	case 1:
		call = "count_from(" + list + ", " + fmt.Sprint(r.Intn(3)) + ")"
	case 2:
		call = "evens(" + list + ")"
	case 3:
		call = "odds(" + list + ")"
	case 4:
		call = "last_or([" + v.name + "], " + v.name + ")"
	case 5:
		call = "drop_all(" + list + ")"
	default:
		call = "stack(Box{v: " + v.name + "}, " + fmt.Sprint(r.Intn(3)) + ")"
	}
	return "io.inspect(" + call + ")\n"
}

// genLeafInners are the inner types leafDistinctBlock wraps, beside the
// types the rest of the generator draws: rt leaves (Decimal, Bytes, a
// Codepoint, Regex, Duration), Unit, and containers and distincts over
// them. Each is a type and a function of a small number giving a value of
// it; decl, when set, is a declaration the type needs, written in the same
// block.
var genLeafInners = []struct {
	typ, decl string
	val       func(n int) string
}{
	{typ: "Decimal", val: func(n int) string { return fmt.Sprintf("%d.%dd", n, n+1) }},
	{typ: "Bytes", val: func(n int) string { return fmt.Sprintf("String.to_bytes(\"b%d\")", n) }},
	{typ: "Option<Byte>", val: func(n int) string { return fmt.Sprintf("Bytes.get(String.to_bytes(\"b%d\"), 0)", n) }},
	{typ: "Codepoint", val: func(n int) string { return fmt.Sprintf("'%c'", 'a'+rune(n%26)) }},
	{typ: "Unit", val: func(int) string { return "Unit" }},
	{typ: "Regex<Unit>", val: func(n int) string { return fmt.Sprintf("Regex\"a{%d}\"", n+1) }},
	{typ: "Duration", val: func(n int) string { return fmt.Sprintf("Duration.seconds(%d)", n) }},
	{typ: "List<Decimal>", val: func(n int) string { return fmt.Sprintf("[%d.5d, 0.25d]", n) }},
	{typ: "Option<Decimal>", val: func(n int) string { return fmt.Sprintf("Some(%d.5d)", n) }},
	{typ: "(Decimal, Bytes)", val: func(n int) string { return fmt.Sprintf("(%d.5d, String.to_bytes(\"t\"))", n) }},
	{typ: "Map<String, Decimal>", val: func(n int) string { return fmt.Sprintf("{\"k\" => %d.5d}", n) }},
	{typ: "Set<Decimal>", val: func(n int) string { return fmt.Sprintf("Set[%d.5d]", n) }},
	{typ: "Vector<Bytes>", val: func(n int) string { return fmt.Sprintf("Vector[String.to_bytes(\"v%d\")]", n) }},
	{typ: "InnerAmount", decl: "type InnerAmount Decimal end", val: func(n int) string { return fmt.Sprintf("InnerAmount(%d.5d)", n) }},
	{typ: "(Decimal) -> Decimal", val: func(n int) string { return fmt.Sprintf("fn dd: Decimal -> dd + %d.5d", n) }},
}

// leafDistinctBlock is a statement block that declares a distinct type over
// one of genLeafInners and builds, destructures, matches, shows and maps
// with it: the call form prefix or piped, a destructuring binding, a `case`
// arm, a destructuring lambda parameter, and the type name as a function
// value. A distinct over a function is called instead of shown. It draws
// from g.wrap only and names from g.wn, so the program around it is the one
// it would be without it.
func (g *gen) leafDistinctBlock() string {
	r := g.wrap
	g.wn++
	in := genLeafInners[r.Intn(len(genLeafInners))]
	name := fmt.Sprintf("Wrap%d", g.wn)
	v := func(i int) string { return fmt.Sprintf("w%d_%d", g.wn, i) }
	a, b := in.val(r.Intn(5)), in.val(r.Intn(5))
	var out strings.Builder
	out.WriteString("begin\n")
	if in.decl != "" {
		out.WriteString(in.decl + "\n")
	}
	out.WriteString("type " + name + " " + in.typ + " end\n")
	if r.Intn(2) == 0 {
		fmt.Fprintf(&out, "%s = %s(%s)\n", v(0), name, a)
	} else {
		fmt.Fprintf(&out, "%s = %s |> %s()\n", v(0), pipeHead(a), name)
	}
	fmt.Fprintf(&out, "%s(%s) = %s\n", name, v(1), v(0))
	show := func(x string) string { return x }
	if strings.HasPrefix(in.typ, "(Decimal) ->") {
		show = func(x string) string { return x + "(1.0d)" }
	}
	fmt.Fprintf(&out, "io.inspect(%s)\n", show(v(1)))
	if !strings.Contains(in.typ, "->") {
		fmt.Fprintf(&out, "io.inspect(%s)\n", v(0))
	}
	fmt.Fprintf(&out, "io.inspect(case %s\n%s(%s) -> %s\nend)\n", v(0), name, v(2), show(v(2)))
	fmt.Fprintf(&out, "%s = [%s, %s] |> Iter.map(%s) |> Iter.to_list()\n", v(3), a, b, name)
	fmt.Fprintf(&out, "io.inspect(Iter.map(%s, fn %s(%s) -> %s) |> Iter.to_list())\n", v(3), name, v(4), show(v(4)))
	out.WriteString("end\n")
	return out.String()
}

// divergingBlock is a statement block holding an `Iter.loop`, or an
// Iter.map, filter, each, reduce (seeded by its lambda or by `from:`), find,
// any_match?, all_match?, drop_while or flat_map callback or a Map.map_values one, or an
// iter-sensitive helper passed as one, whose tail `case` or `if`
// leaves in every arm: by `break`, `break v`, `continue` and `return v`, in
// bare arms and block arms, with a `case` nested in an arm, and as a binding
// whose arms all leave followed by statements that never run. A loop counts
// up to a limit, and a `continue` sits on an arm no value takes, so every
// program ends. It reads an Int the program bound earlier when there is one.
// It draws from g.div only and names from g.dn, so the program around it is
// the one it would be without it.
func (g *gen) divergingBlock(sc []gvar) string {
	r := g.div
	g.dn++
	name := fmt.Sprintf("dv%d", g.dn)
	src := func() string {
		var ints []string
		for _, v := range sc {
			switch v.t.k {
			case "Int":
				ints = append(ints, v.name)
			case "List":
				ints = append(ints, "Iter.count("+v.name+")")
			}
		}
		if len(ints) == 0 || r.Intn(3) == 0 {
			return fmt.Sprint(r.Intn(10))
		}
		return ints[r.Intn(len(ints))]
	}
	// leave is an arm body ending in exit, sometimes a block that shows
	// shown first.
	leave := func(exit, shown string) string {
		if r.Intn(2) == 0 {
			return exit
		}
		return "\nio.inspect(" + shown + ")\n" + exit
	}
	// arms are a `case` on an Int's arms: one stops with stop, one no
	// value reaches goes round with `continue`, and the wildcard, last,
	// leaves with next. The first two come in either order.
	arms := func(subject, limit, stop, next string) string {
		first := []string{
			limit + " -> " + leave(stop, subject),
			"-1 -> " + leave("continue", subject),
		}
		if r.Intn(2) == 0 {
			first[0], first[1] = first[1], first[0]
		}
		return first[0] + "\n" + first[1] + "\n_ -> " + leave(next, subject) + "\n"
	}
	limit := fmt.Sprint(1 + r.Intn(3))
	stop := "break di + " + src()
	next := "return di + 1"
	var loopBody string
	switch r.Intn(5) {
	case 0:
		loopBody = "case di\n" + arms("di", limit, stop, next) + "end"
	case 1:
		// A `case` nested in the wildcard arm, whose arms all leave too.
		nested := "case di < " + limit + "\nTrue -> " + leave(next, "di") + "\nFalse -> " + leave("continue", "di") + "\nend"
		loopBody = "case di\n" + limit + " -> " + leave(stop, "di") + "\n-1 -> " + leave("continue", "di") +
			"\n_ ->\n" + nested + "\nend"
	case 2:
		loopBody = "if di == " + limit + " then\n" + leave(stop, "di") + "\nelse\n" + leave(next, "di") + "\nend"
	case 3:
		// A binding whose arms all leave, the body's last statement: code
		// after it is unreachable, which the checker refuses.
		loopBody = "dy = case di\n" + arms("di", limit, stop, next) + "end"
	default:
		loopBody = "case di > " + limit + "\nTrue -> " + leave("break di", "di") + "\nFalse -> " + leave(next, "di") + "\nend"
	}
	loop := "Iter.loop(0, fn di ->\n" + loopBody + "\nend)"
	xs := "[1, 2, 3]"
	switch r.Intn(10) {
	case 8:
		// An iter-sensitive helper, declared beside the program's helpers,
		// as the callback itself, positional, piped or by name, a fold's
		// and a loop's with the starting value as `from:`: its `continue`
		// skips the element, and its `break` and `break v` stop the
		// iteration, as the callback's own would.
		if g.local {
			// The helpers are nested fns, and only a top-level function may
			// use `break` or `continue`.
			return "begin\n" + name + " = " + loop + "\nio.inspect(" + name + ")\nend\n"
		}
		helper := fmt.Sprintf("dsig%d", g.dn)
		declare := func(params, body string) {
			g.helpers = append(g.helpers, "fn "+helper+"("+params+") -> "+body+"\nend")
		}
		switch r.Intn(4) {
		case 0:
			declare("dacc: Int, dx: Int", "Int\ncase dx\n"+
				arms("dx", "2", []string{"break", "break dacc + 7"}[r.Intn(2)], "return dacc + dx * 10")+"end")
			call := []string{"Iter.reduce(" + xs + ", " + helper, xs + " |> Iter.reduce(" + helper, "Iter.reduce(" + xs + ", f: " + helper}[r.Intn(3)]
			return "begin\n" + name + " = " + call + ", from: " + src() + ")\nio.inspect(" + name + ")\nend\n"
		case 1:
			// The state counts up to the limit, where the helper stops the
			// loop.
			declare("di: Int", "Int\ncase di\n"+
				arms("di", limit, []string{"break", "break di + 7"}[r.Intn(2)], "return di + 1")+"end")
			return "begin\n" + name + " = Iter.loop(0, " + helper + ")\nio.inspect(" + name + ")\nend\n"
		case 2:
			helper += "?"
			declare("dx: Int", "Bool\ncase dx\n"+
				arms("dx", "2", []string{"break", "break True", "break False"}[r.Intn(3)], "return dx == 1")+"end")
			cb := []string{helper, "f: " + helper}[r.Intn(2)]
			return "begin\n" + name + " = Iter.find(" + xs + ", " + cb + ")\nio.inspect(" + name + ")\nend\n"
		}
		declare("dx: Int", "Int\ncase dx\n"+
			arms("dx", "2", []string{"break", "break dx + 7"}[r.Intn(2)], "return dx * 10")+"end")
		if r.Intn(2) == 0 {
			return "begin\n" + name + " = " + xs + " |> Iter.map(" + helper + ") |> Iter.to_list()\nio.inspect(" + name + ")\nend\n"
		}
		return "begin\n" + name + " = Iter.map(" + xs + ", " + helper + ") |> Iter.to_list()\nio.inspect(" + name + ")\nend\n"
	case 7:
		// The other callback positions: find, any_match?, all_match?, drop_while,
		// flat_map and Map.map_values.
		pred := "fn dx -> case dx\n" + arms("dx", "2", []string{"break", "break True", "break False"}[r.Intn(3)], "return dx == 1") + "end"
		switch r.Intn(6) {
		case 0, 1, 2:
			op := []string{"find", "any_match?", "all_match?"}[r.Intn(3)]
			return "begin\n" + name + " = Iter." + op + "(" + xs + ", " + pred + ")\nio.inspect(" + name + ")\nend\n"
		case 3:
			return "begin\n" + name + " = Iter.drop_while(" + xs + ", " + pred + ") |> Iter.to_list()\nio.inspect(" + name + ")\nend\n"
		case 4:
			cb := "fn dx -> case dx\n" + arms("dx", "2", "break [dx, "+src()+"]", "return [dx, dx]") + "end"
			return "begin\n" + name + " = Iter.flat_map(" + xs + ", " + cb + ") |> Iter.to_list()\nio.inspect(" + name + ")\nend\n"
		}
		cb := "fn dx -> case dx\n" + arms("dx", "2", "break dx + "+src(), "return dx * 10") + "end"
		return "begin\n" + name + " = Map.map_values({\"a\" => 1, \"b\" => 2, \"c\" => 3}, " + cb + ")\nio.inspect(" + name + ")\nend\n"
	case 0, 1, 2:
		return "begin\n" + name + " = " + loop + "\nio.inspect(" + name + ")\nend\n"
	case 3:
		// The loop inside a lambda.
		lam := strings.ReplaceAll(loop, "Iter.loop(0, fn di ->", "Iter.loop(dn, fn di ->")
		return "begin\n" + name + " = fn dn: Int -> " + lam + "\nio.inspect(" + name + "(0))\nend\n"
	case 4:
		var cb string
		switch r.Intn(3) {
		case 0:
			cb = "fn dx -> case dx\n" + arms("dx", "2", "break dx + "+src(), "return dx") + "end"
		case 1:
			cb = "fn dx -> if dx < 2 then\n" + leave("continue", "dx") + "\nelse\n" + leave("break dx + "+src(), "dx") + "\nend"
		default:
			cb = "fn dx ->\ndy = case dx\n" + arms("dx", "2", "break dx", "return dx") + "end\nio.inspect(dx)\ndy\nend"
		}
		return "begin\n" + name + " = Iter.map(" + xs + ", " + cb + ") |> Iter.to_list()\nio.inspect(" + name + ")\nend\n"
	case 5:
		cb := "fn dx -> case dx\n" + arms("dx", "2", "break", "return dx == 1") + "end"
		return "begin\n" + name + " = Iter.filter(" + xs + ", " + cb + ") |> Iter.to_list()\nio.inspect(" + name + ")\nend\n"
	case 6:
		cb := "fn dx -> case dx\n" + arms("dx", "2", "break", "continue") + "end"
		return "begin\nIter.each(" + xs + ", " + cb + ")\nend\n"
	}
	seed := src()
	body := "case dx\n" + arms("dx", "3", "break dacc + dx", "return dacc + dx") + "end"
	if r.Intn(2) == 0 {
		// The starting value given by name, beside a lambda without one.
		return "begin\n" + name + " = Iter.reduce(" + xs + ", " + seed + ", fn dacc, dx -> " + body + ")\nio.inspect(" + name + ")\nend\n"
	}
	return "begin\n" + name + " = Iter.reduce(" + xs + ", " + seed + ", fn dacc, dx -> " + body + ")\nio.inspect(" + name + ")\nend\n"
}

// genDisplayValues are concrete values of types that implement Display, as
// functions of a small number: scalars in each register bank, a String, a
// derived generic struct and a list.
var genDisplayValues = []func(n int) string{
	func(n int) string { return fmt.Sprint(n) },
	func(n int) string { return fmt.Sprintf("\"e%d\"", n) },
	func(n int) string { return []string{"True", "False"}[n%2] },
	func(n int) string { return fmt.Sprintf("%d.5", n) },
	func(n int) string { return fmt.Sprintf("Box{v: %d}", n) },
}

// erasedBlock is a statement block that stores concrete values where
// Display's existential is expected, in every position that moves a value
// into it: a nested fn's result and early `return`, `if` and `case` arms as
// a result and under a binding annotation, an annotated binding, an
// argument, an argument a lambda passes on, a struct field, a
// list's elements, a lambda's result under an annotated function type, a
// list held as Display itself, a tuple's part, a map's values and a
// record's field paired by `Iter.with_index`. Each value is then shown
// through the existential. It draws from g.dyn
// only and names from g.en, so the program around it is the one it would be
// without it.
func (g *gen) erasedBlock() string {
	r := g.dyn
	g.en++
	name := func(s string) string { return fmt.Sprintf("%s%d", s, g.en) }
	val := func() string { return genDisplayValues[r.Intn(len(genDisplayValues))](r.Intn(10)) }
	show := func(e string) string { return "io.print(Display.to_string(" + e + "))\n" }
	var out strings.Builder
	out.WriteString("begin\n")
	switch r.Intn(13) {
	case 9:
		a := genDisplayValues[r.Intn(len(genDisplayValues))]
		fmt.Fprintf(&out, "%s: Display = [%s, %s]\n", name("ev"), a(1), a(2))
		out.WriteString(show(name("ev")))
	case 10:
		fmt.Fprintf(&out, "%s: (Display, Int) = (%s, %d)\n(%s, %s) = %s\n", name("ev"), val(), r.Intn(10),
			name("ea"), name("eb"), name("ev"))
		fmt.Fprintf(&out, "io.print(\"${Display.to_string(%s)} ${Int.to_string(%s)}\")\n", name("ea"), name("eb"))
	case 11:
		fmt.Fprintf(&out, "%s: Map<String, Display> = Map.put(Map.put({}, \"a\", %s), \"b\", %s)\n", name("ev"), val(), val())
		fmt.Fprintf(&out, "io.print(Map.values(%s) |> Iter.map(Display.to_string) |> String.join(\",\"))\n", name("ev"))
	case 12:
		fmt.Fprintf(&out, "%s: Display = %s\n%s = [{n: 1, d: %s}]\n", name("ed"), val(), name("ev"), name("ed"))
		fmt.Fprintf(&out, "io.print(%s |> Iter.with_index() |> Iter.map(fn (i, x) -> \"${Int.to_string(i)}:${Display.to_string(x.d)}\") |> String.join(\",\"))\n", name("ev"))
	case 0:
		fmt.Fprintf(&out, "fn %s() -> Display\n%s\nend\n", name("er"), val())
		out.WriteString(show(name("er") + "()"))
	case 1:
		fmt.Fprintf(&out, "fn %s(c: Bool) -> Display\nif c then\nreturn %s\nend\n%s\nend\n", name("er"), val(), val())
		out.WriteString(show(name("er") + "(" + g.boolLitFrom(r) + ")"))
	case 2:
		a, b := genDisplayValues[r.Intn(len(genDisplayValues))], r.Intn(10)
		fmt.Fprintf(&out, "fn %s(c: Bool) -> Display\nif c then %s else %s\nend\n", name("er"), a(b), a(b+1))
		out.WriteString(show(name("er") + "(" + g.boolLitFrom(r) + ")"))
	case 3:
		a := genDisplayValues[r.Intn(len(genDisplayValues))]
		fmt.Fprintf(&out, "%s: Display = case %d\n0 -> %s\n_ -> %s\nend\n", name("ev"), r.Intn(2), a(1), a(2))
		out.WriteString(show(name("ev")))
	case 4:
		a := genDisplayValues[r.Intn(len(genDisplayValues))]
		fmt.Fprintf(&out, "%s: Display = if %s then %s else %s\n", name("ev"), g.boolLitFrom(r), a(3), a(4))
		out.WriteString(show(name("ev")))
	case 5:
		fmt.Fprintf(&out, "fn %s(d: Display, n: Int) -> String\n\"${Display.to_string(d)}/${Int.to_string(n)}\"\nend\n", name("ef"))
		if r.Intn(2) == 0 {
			fmt.Fprintf(&out, "io.print(%s(%s, 1))\n", name("ef"), val())
		} else {
			fmt.Fprintf(&out, "%s = fn n: Int -> %s(%s, n)\nio.print(%s(2))\n", name("ep"), name("ef"), val(), name("ep"))
		}
	case 6:
		fmt.Fprintf(&out, "struct %s\nd: Display\nend\n", name("Held"))
		fmt.Fprintf(&out, "%s = %s{d: %s}\n", name("ev"), name("Held"), val())
		out.WriteString(show(name("ev") + ".d"))
	case 7:
		fmt.Fprintf(&out, "%s: List<Display> = [%s, %s]\n", name("ev"), val(), val())
		fmt.Fprintf(&out, "io.print(%s |> Iter.map(Display.to_string) |> String.join(\",\"))\n", name("ev"))
	default:
		a := genDisplayValues[r.Intn(len(genDisplayValues))]
		fmt.Fprintf(&out, "%s: (Bool) -> Display = fn c -> if c then %s else %s\n", name("ev"), a(5), a(6))
		out.WriteString(show(name("ev") + "(" + g.boolLitFrom(r) + ")"))
	}
	out.WriteString("end\n")
	return out.String()
}

// fixedKindBlock is a statement block that writes a value where its type
// is already fixed by what surrounds it: an empty list literal after or
// before a typed one (a lambda's and a nested fn's returns, a recursive
// nested fn's tail, `break` in an `Iter.map` callback, `break`, `return`
// and the tail of an `Iter.loop` over `List<Int>` state, a tuple compared
// with another, a generic struct's field), or a value of an embedded type
// where its embedding enum's `Iter` is expected (an annotated binding, a
// distinct tuple's payload, a field default, a spread, `Struct.update`, a
// Vector's elements, and Captured holding the embedded type). It draws
// from g.fix only and names from g.fn, so the program around it is the one
// it would be without it.
func (g *gen) fixedKindBlock() string {
	r := g.fix
	g.fn++
	name := func(s string) string { return fmt.Sprintf("%s%d", s, g.fn) }
	n := r.Intn(4)
	var out strings.Builder
	out.WriteString("begin\n")
	fig, pt, fc := name("Fig"), name("Fig")+"."+name("Pt"), name("fc")
	embeds := func() {
		fmt.Fprintf(&out, "struct %s\nr: Int\nend\n", name("Ring"))
		fmt.Fprintf(&out, "enum %s\nembeds %s\n%s\nend\n", fig, name("Ring"), name("Pt"))
		fmt.Fprintf(&out, "%s = %s{r: %d}\n", fc, name("Ring"), n)
	}
	switch r.Intn(12) {
	case 0:
		fmt.Fprintf(&out, "%s = fn x: Int ->\nif x > 1 then\nreturn []\nend\nif x < 1 then\nreturn [x]\nend\n[x, x]\nend\n", name("fl"))
		fmt.Fprintf(&out, "io.inspect(%s(%d))\n", name("fl"), n)
	case 1:
		fmt.Fprintf(&out, "fn %s(x: Int) -> List<Int>\nif x > 1 then\nreturn [x]\nend\n[]\nend\n", name("fe"))
		fmt.Fprintf(&out, "io.inspect(%s(%d))\n", name("fe"), n)
	case 2:
		fmt.Fprintf(&out, "fn %s(x: Int) -> List<Int>\nif x > 0 then\nio.inspect(%s(x - 1))\nend\n[]\nend\n", name("fr"), name("fr"))
		fmt.Fprintf(&out, "io.inspect(%s(%d))\n", name("fr"), n)
	case 3:
		fmt.Fprintf(&out, "%s = [1, 2, 3]\n|> Iter.map(fn x ->\nif x > %d then\nbreak []\nend\nif x > 1 then\nbreak [x]\nend\n[x, x]\nend)\n|> Iter.to_list()\n", name("fm"), n)
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("fm"))
	case 4:
		exits := []string{"break []", "return []", "break acc"}
		fmt.Fprintf(&out, "%s = Iter.loop([1], fn acc: List<Int> ->\nif Iter.count(acc) > %d then\nbreak []\nend\nif Iter.count(acc) == 0 then\n%s\nend\n[1, ..acc]\nend)\n", name("fo"), n, exits[r.Intn(len(exits))])
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("fo"))
	case 5:
		rhs := []string{"[]", fmt.Sprintf("[%d]", n)}[r.Intn(2)]
		fmt.Fprintf(&out, "io.print((%d, []) == (%d, %s))\n", n, n, rhs)
	case 6:
		fmt.Fprintf(&out, "%s: Captured<List<Int>> = Captured{value: [], output: \"\", errors: \"\", transcript: \"\"}\n", name("fk"))
		fmt.Fprintf(&out, "io.inspect(%s.value)\n", name("fk"))
	case 7:
		embeds()
		fmt.Fprintf(&out, "%s: Iter<%s> = [%s, %s]\n", name("fi"), fig, fc, pt)
		fmt.Fprintf(&out, "io.print(Iter.count(%s))\n", name("fi"))
	case 8:
		embeds()
		fmt.Fprintf(&out, "type %s (Iter<%s>, Int) end\n", name("Pair"), fig)
		fmt.Fprintf(&out, "%s(%s, %s) = %s([%s], %d)\n", name("Pair"), name("fi"), name("fq"), name("Pair"), fc, n)
		fmt.Fprintf(&out, "io.print(Iter.count(%s) + %s)\n", name("fi"), name("fq"))
	case 9:
		embeds()
		fmt.Fprintf(&out, "struct %s\nit: Iter<%s> = [%s{r: 1}]\nn: Int = 0\nend\n", name("Held"), fig, name("Ring"))
		fmt.Fprintf(&out, "%s = %s{}\n", name("fh"), name("Held"))
		switch r.Intn(3) {
		case 0:
			fmt.Fprintf(&out, "%s = {..%s, it: [%s, %s]}\n", name("fg"), name("fh"), fc, fc)
		case 1:
			fmt.Fprintf(&out, "%s = Struct.update(updates: {it: [%s, %s]}, original: %s)\n", name("fg"), fc, fc, name("fh"))
		default:
			fmt.Fprintf(&out, "%s = %s{it: [%s], n: Iter.count(%s.it)}\n", name("fg"), name("Held"), fc, name("fh"))
		}
		fmt.Fprintf(&out, "io.print(Iter.count(%s.it))\n", name("fg"))
	case 10:
		embeds()
		if r.Intn(2) == 0 {
			fmt.Fprintf(&out, "%s: Vector<Iter<%s>> = Vector[[%s], [%s, %s]]\n", name("fv"), fig, fc, pt, fc)
		} else {
			fmt.Fprintf(&out, "%s: Vector<Captured<%s>> = Vector[Captured{value: %s, output: \"\", errors: \"\", transcript: \"\"}]\n", name("fv"), fig, fc)
		}
		fmt.Fprintf(&out, "io.print(Vector.length(%s))\n", name("fv"))
	default:
		fmt.Fprintf(&out, "%s: Vector<Iter<Int>> = Vector[[%d], [1, 2]]\n", name("fv"), n)
		fmt.Fprintf(&out, "io.print(%s |> Iter.map(Iter.count) |> Iter.reduce(0, fn t, c -> t + c))\n", name("fv"))
	}
	out.WriteString("end\n")
	return out.String()
}

// genIterDecls are the file-level declarations iterBlock's user sources
// read: a user Iter source that writes its own known_count, and a distinct
// with its own Discrete impl, one that counts and one that leaves
// steps_between to the default. Written only when a block names them.
const genIterDecls = `struct ItPair
    a: Int
    b: Int
end

impl Iter for ItPair
    fn each_while?(p: ItPair, yield: (Int) -> Bool) -> Bool
        if yield(p.a) then yield(p.b) else False
    end

    fn known_count(_p: ItPair) -> Option<Int>
        Some(2)
    end
end

type ItId Int end

derive Equatable for ItId
derive Comparable for ItId

impl Discrete for ItId
    fn next(ItId(n)) -> Option<ItId>
        Some(ItId(n + 1))
    end

    fn steps_between(ItId(a), ItId(b)) -> Option<Int>
        Some(b - a)
    end
end

type ItLap Int end

derive Equatable for ItLap
derive Comparable for ItLap

impl Discrete for ItLap
    fn next(ItLap(n)) -> Option<ItLap>
        if n >= 9 then None else Some(ItLap(n + 1))
    end
end
`

// iterBlock is a statement block over iteration and containers of function
// values: a list of lambdas through every Iter stage that builds a
// container or a tuple from it (concat, zip, chunks, flatten, flat_map,
// to_vector, to_map, group_by, repeat, iterate) and a list pattern over
// one; vector and map literals of lambdas; flat_map and flatten over a
// String, Range, Set or Vector inner part; a user source with its own
// known_count and a Range over a user Discrete type (genIterDecls); a
// Range's own members, ranges as set elements and a Bool range; Iter.loop
// over a function state, an if-pattern tail and a defaulted parameter;
// and an empty Set or Vector passed as an Iter. It draws from g.itr only
// and names from g.itn, so the program around it is the one it would be
// without it.
func (g *gen) iterBlock() string {
	r := g.itr
	g.itn++
	name := func(s string) string { return fmt.Sprintf("%s%d", s, g.itn) }
	a, b, k := 1+r.Intn(5), 2+r.Intn(4), r.Intn(4)
	fs := name("it")
	lambdas := fmt.Sprintf("[fn x: Int -> x + %d, fn x: Int -> x * %d]", a, b)
	apply := func(src string) string {
		return fmt.Sprintf("io.inspect(%s |> Iter.map(fn f -> f(%d)) |> Iter.to_list())\n", src, k)
	}
	var out strings.Builder
	out.WriteString("begin\n")
	switch r.Intn(10) {
	case 0:
		sub := r.Intn(10)
		if sub != 4 && sub != 8 && sub != 9 {
			fmt.Fprintf(&out, "%s = %s\n", fs, lambdas)
		}
		switch sub {
		case 0:
			out.WriteString(apply(fmt.Sprintf("Iter.concat(%s, %s)", fs, fs)))
		case 1:
			fmt.Fprintf(&out, "io.inspect(Iter.zip([%d, %d], %s) |> Iter.map(fn (n, f) -> f(n)) |> Iter.to_list())\n", a, b, fs)
		case 2:
			fmt.Fprintf(&out, "io.inspect(Iter.chunks(%s, %d) |> Iter.map(fn c -> Iter.count(c)) |> Iter.to_list())\n", fs, 1+r.Intn(2))
		case 3:
			out.WriteString(apply(fmt.Sprintf("Iter.flatten([%s, %s])", fs, fs)))
		case 4:
			out.WriteString(apply(fmt.Sprintf("[%d, %d] |> Iter.flat_map(fn n -> [fn y: Int -> y + n])", a, b)))
		case 5:
			fmt.Fprintf(&out, "%s = Iter.to_vector(%s)\nio.inspect(Vector.length(%s))\n", name("iv"), fs, name("iv"))
			out.WriteString(apply(name("iv")))
		case 6:
			fmt.Fprintf(&out, "%s = Iter.to_map(Iter.with_index(%s))\nio.inspect(Map.keys(%s))\n", name("im"), fs, name("im"))
		case 7:
			fmt.Fprintf(&out, "io.inspect(Map.keys(Iter.group_by(%s, fn f -> Int.remainder(f(%d), 2))))\n", fs, k)
		case 8:
			out.WriteString(apply(fmt.Sprintf("Iter.repeat(fn x: Int -> x + %d) |> Iter.take(%d)", a, 1+k)))
		default:
			out.WriteString(apply(fmt.Sprintf("Iter.iterate(fn x: Int -> x, fn f -> fn x: Int -> f(x) + %d) |> Iter.take(%d)", a, 1+k)))
		}
	case 1:
		fmt.Fprintf(&out, "%s = %s\n", fs, lambdas)
		fmt.Fprintf(&out, "case %s\n[] -> io.inspect(0)\n[f, ..] -> io.inspect(f(%d))\nend\n", fs, k)
		fmt.Fprintf(&out, "%s = Vector[fn x: Int -> x + %d, fn x: Int -> x * %d]\n", name("iv"), a, b)
		fmt.Fprintf(&out, "case Vector.get(%s, 1)\nSome(f) -> io.inspect(f(%d))\nNone -> io.inspect(0)\nend\n", name("iv"), k)
		fmt.Fprintf(&out, "%s = {\"a\" => fn x: Int -> x + %d}\n", name("im"), a)
		fmt.Fprintf(&out, "case Map.get(%s, \"a\")\nSome(f) -> io.inspect(f(%d))\nNone -> io.inspect(0)\nend\n", name("im"), k)
	case 2:
		inner := []string{
			`fn s -> s`,
			fmt.Sprintf(`fn s -> 1..String.length(s) + %d`, k),
			`fn s -> Set[s]`,
			`fn s -> Vector[s, s]`,
		}[r.Intn(4)]
		fmt.Fprintf(&out, "io.inspect([\"ab\", \"c\"] |> Iter.flat_map(%s) |> Iter.to_list())\n", inner)
		flat := []string{`["ab", "c"]`, fmt.Sprintf("[1..%d, %d..=%d]", a, b, b+k), fmt.Sprintf("[Set[%d], Set[%d]]", a, b), fmt.Sprintf("Vector[Vector[%d], Vector[%d, %d]]", a, b, k)}[r.Intn(4)]
		fmt.Fprintf(&out, "io.inspect(Iter.flatten(%s) |> Iter.to_list())\n", flat)
	case 3:
		fmt.Fprintf(&out, "%s = ItPair{a: %d, b: %d}\n", name("ip"), a, b)
		fmt.Fprintf(&out, "fn %s(xs: Iter<Int>) -> Int\nIter.count(xs)\nend\n", name("tot"))
		fmt.Fprintf(&out, "io.inspect(%s(%s))\n", name("tot"), name("ip"))
		fmt.Fprintf(&out, "io.inspect(Iter.known_count(%s))\n", name("ip"))
		fmt.Fprintf(&out, "io.inspect(%s |> Iter.map(fn x -> x + %d) |> Iter.to_list())\n", name("ip"), k)
	case 4:
		fmt.Fprintf(&out, "%s = ItId(%d)..ItId(%d)\n", name("ir"), a, a+b)
		fmt.Fprintf(&out, "io.inspect(%s |> Iter.map(fn ItId(n) -> n) |> Iter.to_list())\n", name("ir"))
		fmt.Fprintf(&out, "io.inspect(Iter.known_count(%s))\n", name("ir"))
		fmt.Fprintf(&out, "io.inspect(Iter.zip([%d], %s) |> Iter.count())\n", k, name("ir"))
		fmt.Fprintf(&out, "io.inspect(Iter.known_count(ItLap(%d)..ItLap(%d)))\n", a, a+k)
		fmt.Fprintf(&out, "io.inspect(ItLap(%d)..=ItLap(%d) |> Iter.count())\n", a, a+k)
	case 5:
		fmt.Fprintf(&out, "io.print(Range.to_string(%d..%d))\n", a, a+b)
		fmt.Fprintf(&out, "io.print(Range.inspect(%d..=%d))\n", a, a+b)
		fmt.Fprintf(&out, "io.inspect(Range.known_count(%d..%d))\n", a, a+b)
		fmt.Fprintf(&out, "io.inspect(Range.each_while?(%d..=%d, fn n -> n < %d))\n", a, a+b, a+k)
		fmt.Fprintf(&out, "io.inspect(Iter.to_set([%d..%d, %d..%d]))\n", a, b, a, b)
		fmt.Fprintf(&out, "io.inspect(Range.contains?(False..=True, %s))\n", g.boolLitFrom(r))
	case 6:
		fmt.Fprintf(&out, "%s = Iter.loop(fn x: Int -> x, fn g ->\nif g(0) > %d then break g\nfn x: Int -> g(x) + 1\nend)\nio.inspect(%s(%d))\n", name("il"), k, name("il"), a)
	case 7:
		fmt.Fprintf(&out, "%s: Option<Int> = Some(%d)\n", name("io"), a)
		fmt.Fprintf(&out, "io.inspect(Iter.loop(0, fn n ->\nif n > %d then break n\nif Some(v) = %s then n + v else n + 1\nend))\n", b+k, name("io"))
		fmt.Fprintf(&out, "io.inspect(Iter.loop(0, fn n, step = %d ->\nif n > %d then break n\nn + step\nend))\n", a, b+k)
	case 8:
		fmt.Fprintf(&out, "fn %s(xs: Iter<Int>) -> Int\nIter.count(xs)\nend\n", name("tot"))
		fmt.Fprintf(&out, "io.inspect(%s(Set[]))\nio.inspect(%s(Vector[]))\nio.inspect(%s(Set[%d, %d]))\n", name("tot"), name("tot"), name("tot"), a, a+10)
	default:
		fmt.Fprintf(&out, "%s = %s\n", fs, lambdas)
		fmt.Fprintf(&out, "io.inspect(%s)\n", fs)
		out.WriteString(apply(fmt.Sprintf("[fn x: Int -> x, ..%s]", fs)))
	}
	out.WriteString("end\n")
	return out.String()
}

// patternBlock is a statement block that declares a distinct type over a
// tuple, and over a list or a map, and an enum that holds one, and matches
// them as sub-patterns: inside a tuple pattern in a `case`, a destructuring
// binding and a binding `else`, in a variant's payload, struct field and
// `as` pattern, and a list or map pattern through the distinct, bare or by
// its name. Or it declares an enum and a `typealias` of it, and builds and
// matches its variants through the alias, with a record pattern over a
// struct-shaped variant's payload (`.Rec({w:, h:})`). Or it matches a string
// prefix, by `assert pattern = value` in a test (inTest) and by a `case`
// elsewhere. Or it rebinds a name through a distinct destructure and a
// function value through a tuple destructure, or reads a function-typed
// field off an enum value and calls it. It draws from g.pat
// only and names from g.pn, so the program around it is the one it would
// be without it.
func (g *gen) patternBlock(inTest bool) string {
	r := g.pat
	g.pn++
	name := func(s string) string { return fmt.Sprintf("%s%d", s, g.pn) }
	pair := name("Pr")
	a, b := r.Intn(4), r.Intn(4)
	str := []string{`"a"`, `"b"`}[r.Intn(2)]
	var out strings.Builder
	out.WriteString("begin\n")
	shape := r.Intn(10)
	if shape < 4 {
		fmt.Fprintf(&out, "type %s (Int, String) end\n", pair)
	}
	switch shape {
	case 0:
		fmt.Fprintf(&out, "%s = (%s(%d, %s), %d)\n", name("pv"), pair, a, str, b)
		fmt.Fprintf(&out, "io.inspect(case %s\n(%s(%d, \"a\"), _) -> 1\n(%s(n, _), %d) -> n\n_ -> 0\nend)\n",
			name("pv"), pair, r.Intn(4), pair, r.Intn(4))
	case 1:
		fmt.Fprintf(&out, "(%s(%s, _), %s) = (%s(%d, %s), %d)\n", pair, name("px"), name("py"), pair, a, str, b)
		fmt.Fprintf(&out, "io.inspect(%s + %s)\n", name("px"), name("py"))
	case 2:
		fmt.Fprintf(&out, "fn %s(m: Option<(%s, Int)>) -> Int\nSome((%s(x, _), %d)) = m else return -1\nx\nend\n",
			name("pf"), pair, pair, r.Intn(3))
		fmt.Fprintf(&out, "io.inspect(%s(Some((%s(%d, %s), %d))))\nio.inspect(%s(None))\n",
			name("pf"), pair, a, str, r.Intn(3), name("pf"))
	case 3:
		en := name("Pe")
		fmt.Fprintf(&out, "enum %s\nRec {p: %s}\nDist %s\nTp (%s, Int)\nNope\nend\n", en, pair, pair, pair)
		vals := []string{
			fmt.Sprintf("%s.Rec{p: %s(%d, %s)}", en, pair, a, str),
			fmt.Sprintf("%s.Dist(%s(%d, %s))", en, pair, a, str),
			fmt.Sprintf("%s.Tp((%s(%d, %s), %d))", en, pair, a, str, b),
			en + ".Nope",
		}
		fmt.Fprintf(&out, "%s = %s\nio.inspect(case %s\n.Rec{p: %s(n, \"a\")} -> n\n.Dist(%s(n, _) as _w) -> n + 10\n.Tp((%s(n, _), m)) -> n + m\n_ -> 0\nend)\n",
			name("pe"), vals[r.Intn(len(vals))], name("pe"), pair, pair, pair)
	case 4:
		stack := name("Stk")
		fmt.Fprintf(&out, "type %s List<Int> end\n", stack)
		head := "[h, ..]"
		if r.Intn(2) == 0 {
			head = stack + head
		}
		fmt.Fprintf(&out, "%s = {r: %d, q: %s([%d, %d])}\nio.inspect(case %s\n{q: %s, ..} -> h\n_ -> 0\nend)\n", name("pr"), a, stack, b, a, name("pr"), head)
		fmt.Fprintf(&out, "io.inspect(case %s([%d])\n%s -> h\n_ -> 0\nend)\n", stack, b, head)
	case 6:
		en, alias := name("Pa"), name("PaAlias")
		fmt.Fprintf(&out, "enum %s\nNum Int\nRec {w: Int, h: Int}\nDot\nend\ntypealias %s %s\n", en, alias, en)
		vals := []string{
			fmt.Sprintf("%s.Num(%d)", alias, a),
			fmt.Sprintf("%s.Rec{w: %d, h: %d}", alias, a, b),
			alias + ".Dot",
		}
		fmt.Fprintf(&out, "%s: %s = %s\nio.inspect(case %s\n%s.Num(n) -> n\n.Rec({w: %d, h:}) -> h + 100\n%s.Rec{w:, h:} -> w * h\n%s.Dot -> -1\nend)\n",
			name("pa"), en, vals[r.Intn(len(vals))], name("pa"), alias, r.Intn(4), alias, alias)
	case 9:
		en := name("Pop")
		fmt.Fprintf(&out, "enum %s\nUn {f: (Int) -> Int, k: Int}\nBi {f: (Int) -> Int, k: Int, m: Int}\nend\n", en)
		vals := []string{
			fmt.Sprintf("%s.Un{f: fn x -> x + %d, k: %d}", en, a, b),
			fmt.Sprintf("%s.Bi{f: fn x -> x * %d, k: %d, m: 1}", en, a, b),
		}
		fmt.Fprintf(&out, "%s = %s\n%s = %s.f\nio.inspect(%s(%s.k))\n", name("po"), vals[r.Intn(len(vals))], name("pg"), name("po"), name("pg"), name("po"))
	case 8:
		id, f, v := name("Pid"), name("pf"), name("pn")
		fmt.Fprintf(&out, "type %s Int end\n%s = fn x: Int -> x + %d\n%s = %d\nio.inspect(%s(%s))\n%s(%s) = %s(%s + 1)\n(%s, %s) = (fn x: Int -> x * 2, %s)\nio.inspect(%s(%s))\n",
			id, f, a, v, b, f, v, id, v, id, v, f, v, v, f, v)
	case 7:
		subject := fmt.Sprintf(`"/p/%d"`, a)
		if inTest {
			fmt.Fprintf(&out, "assert \"/p/\" + %s = %s\nio.inspect(%s)\n", name("ps"), subject, name("ps"))
		} else {
			fmt.Fprintf(&out, "io.inspect(case %s\n\"/p/\" + %s -> %s\n_ -> \"\"\nend)\n", subject, name("ps"), name("ps"))
		}
	default:
		kvs := name("Kv")
		fmt.Fprintf(&out, "type %s Map<String, Int> end\n", kvs)
		inner := `{"a" => v}`
		if r.Intn(2) == 0 {
			inner = kvs + `{"a" => v}`
		}
		fmt.Fprintf(&out, "%s = {\"k\" => %s({%s => %d})}\nio.inspect(case %s\n{\"k\" => %s} -> v\n_ -> 0\nend)\n", name("pm"), kvs, str, a, name("pm"), inner)
	}
	out.WriteString("end\n")
	return out.String()
}

// callBlock is a statement block of calls placed by name, functions passed
// as values and the sources std's concurrency functions take: named
// arguments to the concurrency functions in any order, a named function
// spawned as a task, and `Task.spawn_all` over each kind of Iter.
func (g *gen) callBlock() string {
	r := g.call
	g.cn++
	name := func(s string) string { return fmt.Sprintf("%s%dc", s, g.cn) }
	n := r.Intn(4)
	var out strings.Builder
	out.WriteString("begin\n")
	switch r.Intn(13) {
	case 12:
		// A lambda: an operator, one parameter used twice, a filter's
		// predicate and a tuple literal.
		forms := []string{"Iter.map([1, %d], fn x -> x * 2 + 1)", "Iter.map([1, %d], fn x -> x * x)", "Iter.filter([1, %d], fn x -> x > 1)", "Iter.map([1, %d], fn x -> (x, 0))"}
		fmt.Fprintf(&out, "io.inspect(%s |> Iter.to_list())\n", fmt.Sprintf(forms[r.Intn(len(forms))], n))
	case 11:
		// A lambda or a copy of a function that leaves a slot with a
		// computed default unmentioned, before a slot it names or after the
		// one it passes.
		fmt.Fprintf(&out, "fn %s(a: Int, b: Int = a + %d, c: Int = 0) -> Int\na * 100 + b * 10 + c\nend\n", name("cpf"), n)
		values := []string{"fn x: Int -> %s(x, c: 1)", "%s", "fn x: Int -> %s(c: 2, a: x)"}
		fmt.Fprintf(&out, "%s = %s\n", name("cpg"), fmt.Sprintf(values[r.Intn(len(values))], name("cpf")))
		fmt.Fprintf(&out, "io.inspect(%s(%d))\n", name("cpg"), n)
	case 10:
		// A typed literal whose handler answers a function.
		if g.local {
			break
		}
		g.helpers = append(g.helpers, fmt.Sprintf("type %s end\n\nimpl Literal for %s\n"+
			"fn from_fragments(fragments: List<Fragment<Int>>) -> (Int) -> Int\nn = Iter.count(fragments)\nfn x -> x + n\nend\nend",
			name("Adder"), name("Adder")))
		fmt.Fprintf(&out, "%s = %s\"a${%d}\"\n", name("cl"), name("Adder"), n)
		fmt.Fprintf(&out, "io.inspect(%s(%d))\n", name("cl"), n)
	case 9:
		// testing.check, an intrinsic with no body, as a value.
		fmt.Fprintf(&out, "%s: (Bool) -> Result<Bool, testing.AssertionFailure> = testing.check\n", name("cck"))
		fmt.Fprintf(&out, "io.print(Result.ok?(%s(%d > 1)))\n", name("cck"), n)
	case 8:
		// A function with a default named as a value: its full parameter
		// list.
		fmt.Fprintf(&out, "fn %s(x: Int, y: Int = %d) -> Int\nx + y\nend\n", name("cdf"), n)
		fmt.Fprintf(&out, "%s = %s\n", name("cdv"), name("cdf"))
		fmt.Fprintf(&out, "io.inspect(%s(1, 2))\n", name("cdv"))
		fmt.Fprintf(&out, "io.inspect(%s(1))\n", name("cdf"))
	case 6:
		// A lambda with a default, captured by another closure and called
		// there short, by name and through a lambda.
		calls := []string{"%s(2)", "%s(y: 3, x: 2)", "(fn a: Int -> %s(a, 3))(2)", "(fn a: Int -> %s(2, a))(4)"}
		call := fmt.Sprintf(calls[r.Intn(len(calls))], name("cf"))
		fmt.Fprintf(&out, "%s = fn x: Int, y: Int = x + %d -> x * y\n", name("cf"), n)
		fmt.Fprintf(&out, "%s = fn -> %s\n", name("cg"), call)
		fmt.Fprintf(&out, "io.inspect(%s())\n", name("cg"))
	case 7:
		// A lambda over a generic helper, called with a value whose type
		// leaves the Result's error type to the lambda's parameter.
		fmt.Fprintf(&out, "%s = fn x: Option<Result<Int, String>> -> pick(%s, x, Some(Ok(%d)))\n", name("cp"), g.boolLitFrom(r), n)
		fmt.Fprintf(&out, "io.inspect(%s(None))\n", name("cp"))
	case 5:
		// A generic helper with a destructuring parameter and a default
		// that reads its names, called with named arguments.
		g.helpers = append(g.helpers, fmt.Sprintf("fn %s<A, B>((a, b): (A, B), keep: Bool = False, fallback: A = a) -> (B, A)\n"+
			"if keep then\n(b, fallback)\nelse\n(b, a)\nend\nend", name("csw")))
		fmt.Fprintf(&out, "io.inspect(%s(keep: True, (%d, \"x\")))\n", name("csw"), n)
		fmt.Fprintf(&out, "io.inspect(%s((%d, %s), fallback: 9, keep: %s))\n", name("csw"), n, g.boolLitFrom(r), g.boolLitFrom(r))
	case 0:
		fmt.Fprintf(&out, "%s = concurrent %s\n%s = Task.spawn(body: fn -> %d, scope: %s)\nTask.await(task: %s)\nend\n", name("ct"), name("cs"), name("tk"), n, name("cs"), name("tk"))
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("ct"))
	case 1:
		emit := fmt.Sprintf("fn e -> Emit.emit(value: %d, emit: e)", n)
		if r.Intn(2) == 0 {
			emit = fmt.Sprintf("fn e -> Emit.emit(e, value: %d)", n)
		}
		fmt.Fprintf(&out, "%s = concurrent %s\n%s = Stream.new(produce: %s, owner: %s)\nStream.next(stream: %s)\nend\n",
			name("ct"), name("cs"), name("st"), emit, name("cs"), name("st"))
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("ct"))
	case 2:
		fmt.Fprintf(&out, "%s = Context.with_value(value: %d, c: Context.root())\n", name("cx"), n)
		fmt.Fprintf(&out, "io.inspect(Context.value(value_type: Int, c: %s))\n", name("cx"))
	case 3:
		fmt.Fprintf(&out, "fn %s() -> Int\n%d\nend\n", name("cw"), n)
		fmt.Fprintf(&out, "%s = concurrent %s\nTask.await(Task.spawn(%s, %s))\nend\n", name("ct"), name("cs"), name("cs"), name("cw"))
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("ct"))
	default:
		sources := []string{fmt.Sprintf("Vector[%d, 2]", n), fmt.Sprintf("Set[%d]", n), fmt.Sprintf("1..=%d", n+1),
			fmt.Sprintf("[%d] |> Iter.map(fn x: Int -> x + 1)", n), fmt.Sprintf("[%d]", n)}
		fmt.Fprintf(&out, "fn %s(x: Int) -> Int\nx * 2\nend\n", name("cd"))
		fmt.Fprintf(&out, "%s = concurrent %s\nTask.await_all(Task.spawn_all(%s, %s, %s, max_running: %d))\nend\n",
			name("ct"), name("cs"), name("cs"), sources[r.Intn(len(sources))], name("cd"), n+1)
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("ct"))
	}
	out.WriteString("end\n")
	return out.String()
}

// leaveBlock writes a block whose code the IR builder once declined for
// engineering reasons alone: an `and` or `or` whose right operand leaves (a
// block ending in `return`, `break` or `continue`, a `case` or `if` every
// arm of which leaves, in parentheses, under `not` or as a call's argument,
// a failing `?`), a nested fn's destructuring parameter, and a
// `Struct.update` patch that is a value rather than a literal, and a
// partial whose open slot has a computed default, and a Context value keyed
// by a std type with an rt Go type, list patterns over `[]` and of a suffix
// alone, and a value of a block-local type escaping its block.
func (g *gen) leaveBlock() string {
	r := g.leave
	g.ln++
	name := func(s string) string { return fmt.Sprintf("%s%dl", s, g.ln) }
	n := r.Intn(5)
	op, other := "and", "or"
	if r.Intn(2) == 0 {
		op, other = "or", "and"
	}
	// leaving is a right operand that leaves the fn whose result is res,
	// with x an Int in scope.
	leaving := func(res string) string {
		ret := map[string]string{"Bool": "True", "Int": fmt.Sprint(n), "String": `"left"`}[res]
		switch r.Intn(5) {
		case 0:
			return "begin\nreturn " + ret + "\nend"
		case 1:
			return fmt.Sprintf("case x\n%d -> return %s\n_ -> return %s\nend", n, ret, ret)
		case 2:
			return fmt.Sprintf("(if x > %d then return %s else return %s)", n, ret, ret)
		case 3:
			return fmt.Sprintf("not case x\n%d -> return %s\n_ -> return %s\nend", n, ret, ret)
		}
		return fmt.Sprintf("Debug.inspect(case x\n%d -> return %s\n_ -> return %s\nend) == \"True\"", n, ret, ret)
	}
	var out strings.Builder
	out.WriteString("begin\n")
	switch r.Intn(10) {
	case 9:
		// A value of a block-local type, generic or not, escaping the
		// block that declares it.
		if r.Intn(2) == 0 {
			fmt.Fprintf(&out, "%s = begin\nstruct %s\nn: Int\nend\n%s{n: %d}\nend\n", name("lb"), name("Lk"), name("Lk"), n)
		} else {
			fmt.Fprintf(&out, "%s = begin\nstruct %s<T>\nn: T\nend\n%s{n: %d}\nend\n", name("lb"), name("Lk"), name("Lk"), n)
		}
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("lb"))
		fmt.Fprintf(&out, "io.inspect(%s.n + 1)\n", name("lb"))
	case 8:
		// A list pattern over the untyped `[]`, and one that is only a
		// suffix.
		heads := []string{"[_]", "[_, ..]", "[_, _]"}
		fmt.Fprintf(&out, "io.inspect(case []\n%s -> %d\n_ -> %d\nend)\n", heads[r.Intn(3)], n, n+1)
		fmt.Fprintf(&out, "io.inspect(case [%d, %d]\n[_, _, _] -> 0\n[..%s] -> Iter.count(%s)\nend)\n", n, n+1, name("lr"), name("lr"))
	case 7:
		// A Context value keyed by std's rt-backed Duration or Codepoint.
		vals := [][2]string{{fmt.Sprintf("Duration.seconds(%d)", n), "Duration"}, {"'c'", "Codepoint"}}
		v := vals[r.Intn(2)]
		fmt.Fprintf(&out, "%s = Context.with_value(Context.root(), %s)\n", name("lx"), v[0])
		fmt.Fprintf(&out, "io.inspect(Context.value(%s, %s))\n", name("lx"), v[1])
		fmt.Fprintf(&out, "io.inspect(Context.value(Context.root(), %s))\n", v[1])
	case 6:
		// Lambdas over a nested fn whose slot has a computed default, one
		// omitting the slot and one giving it.
		fmt.Fprintf(&out, "fn %s(a: Int, b: Int = a * %d + 1) -> Int\na + b\nend\n", name("lo"), n)
		k := r.Intn(9)
		fmt.Fprintf(&out, "%s = fn -> %s(%d)\n", name("lq"), name("lo"), k)
		fmt.Fprintf(&out, "%s = fn b: Int -> %s(%d, b)\n", name("lqb"), name("lo"), k)
		fmt.Fprintf(&out, "io.inspect(%s())\n", name("lq"))
		fmt.Fprintf(&out, "io.inspect(%s(%d))\n", name("lqb"), r.Intn(9))
	case 5:
		// A Struct.update patch held in a binding or answered by a call.
		fmt.Fprintf(&out, "struct %s\nname: String\nage: Int\nend\n", name("Lu"))
		fmt.Fprintf(&out, "%s = %s{name: \"n\", age: %d}\n", name("lu"), name("Lu"), n)
		patches := []string{"{age: %d}", "{name: \"p\", age: %d}"}
		fmt.Fprintf(&out, "%s = %s\n", name("lp"), fmt.Sprintf(patches[r.Intn(2)], r.Intn(9)))
		if r.Intn(2) == 0 {
			fmt.Fprintf(&out, "io.inspect(Struct.update(%s, %s))\n", name("lu"), name("lp"))
		} else {
			fmt.Fprintf(&out, "io.inspect(Struct.update(updates: %s, original: %s))\n", name("lp"), name("lu"))
		}
	case 0:
		res := []string{"Bool", "Int", "String"}[r.Intn(3)]
		answer := map[string]string{"Bool": "b", "Int": "if b then 1 else 2", "String": `"${b}"`}[res]
		lf := name("lf")
		if res == "Bool" {
			lf += "?"
		}
		fmt.Fprintf(&out, "fn %s(x: Int) -> %s\nb = x > %d %s %s\n%s\nend\n", lf, res, n, op, leaving(res), answer)
		fmt.Fprintf(&out, "io.inspect(%s(%d))\n", lf, n+r.Intn(3)-1)
		fmt.Fprintf(&out, "io.inspect(%s(%d))\n", lf, r.Intn(7)-1)
	case 1:
		// A chain whose last operand leaves.
		fmt.Fprintf(&out, "fn %s(x: Int, y: Bool) -> String\nb = x > %d %s y %s %s\n\"${b}\"\nend\n",
			name("lc"), n, other, op, leaving("String"))
		fmt.Fprintf(&out, "io.inspect(%s(%d, %s))\n", name("lc"), r.Intn(7)-1, g.boolLitFrom(r))
	case 2:
		// `continue` and `break` in an Iter.map callback.
		fmt.Fprintf(&out, "%s = Iter.map([1, 2, 3, 4, 5, 6], fn x ->\n_ = x != %d or begin\ncontinue\nend\n_ = x < %d or begin\nbreak\nend\nx * 10\nend) |> Iter.to_list()\n",
			name("lm"), n+1, n+2+r.Intn(3))
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("lm"))
	case 3:
		// A `?` that fails as the right operand.
		fmt.Fprintf(&out, "fn %s(x: Int) -> Result<Int, String>\nif Int.remainder(x, 2) == 0 then Ok(x) else Err(\"odd ${x}\")\nend\n", name("lh"))
		fmt.Fprintf(&out, "fn %s(x: Int) -> Result<Bool, String>\nOk(x > %d %s try %s(x) > 0)\nend\n", name("lt"), n, op, name("lh"))
		fmt.Fprintf(&out, "io.inspect(%s(%d))\n", name("lt"), r.Intn(7)-1)
	default:
		// A nested fn's destructuring parameter.
		fmt.Fprintf(&out, "fn %s((a, b): (Int, String)) -> String\n\"${b}${a + %d}\"\nend\n", name("ld"), n)
		fmt.Fprintf(&out, "io.inspect(%s((%d, \"d\")))\n", name("ld"), r.Intn(9))
	}
	out.WriteString("end\n")
	return out.String()
}

// holdBlock writes a block over values a container or a variant holds:
// a variant whose payload has one value (Unit, a marker), a Range in an
// Option, a map of Iters, TimedOut inspected, a record hashed,
// `Equatable.equal?` over tuples through a bound, and a partial that leaves
// a defaulted slot open, passed through a generic call.
// boundedBlockStart and boundedBlockEnd fence a block whose loops,
// ranges, spreads and recursion are bounded by construction (erasedBlock,
// fixedKindBlock, iterBlock, patternBlock, callBlock, holdBlock), so
// TestRunInputClassifies can leave it out when it checks that the rest of
// a generated program writes no loop.
const (
	boundedBlockStart = "// bounded block"
	boundedBlockEnd   = "// end bounded block"
)

func boundedBlock(block string) string {
	return boundedBlockStart + "\n" + block + boundedBlockEnd + "\n"
}

func (g *gen) holdBlock() string {
	r := g.hold
	g.hn++
	name := func(s string) string { return fmt.Sprintf("%s%dh", s, g.hn) }
	n := r.Intn(5)
	var out strings.Builder
	out.WriteString("begin\n")
	switch r.Intn(7) {
	case 0:
		if g.local {
			break
		}
		g.helpers = append(g.helpers, fmt.Sprintf("type %s end\n\nderive Equatable for %s\n\n"+
			"enum %s\n%s\nMarked(%s)\nPinged(Unit)\nTagged {m: %s, n: Int}\nend\n\nderive Equatable for %s",
			name("Mk"), name("Mk"), name("Kd"), name("Plain"), name("Mk"), name("Mk"), name("Kd")))
		vals := []string{
			fmt.Sprintf("%s.Marked(%s)", name("Kd"), name("Mk")), fmt.Sprintf("%s.Pinged(Unit)", name("Kd")),
			fmt.Sprintf("%s.Tagged{m: %s, n: %d}", name("Kd"), name("Mk"), n), fmt.Sprintf("%s.%s", name("Kd"), name("Plain")),
		}
		v := vals[r.Intn(len(vals))]
		fmt.Fprintf(&out, "%s = %s\n", name("hv"), v)
		fmt.Fprintf(&out, "%s = [(%s, %d)]\n", name("hk"), name("hv"), n)
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("hk"))
		fmt.Fprintf(&out, "io.inspect(%s == %s)\n", name("hv"), vals[r.Intn(len(vals))])
		fmt.Fprintf(&out, "io.print(case %s\n%s.Pinged(u) -> Debug.inspect(u)\n%s.Marked(m) -> Debug.inspect(m)\n_ -> \"other\"\nend)\n",
			name("hv"), name("Kd"), name("Kd"))
	case 1:
		// A Range spelled without `..`, which mayLoop reads as a loop.
		fmt.Fprintf(&out, "%s = Some(Range.from(%d))\n", name("hr"), n)
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("hr"))
		fmt.Fprintf(&out, "io.inspect(%s == Some(Range.from(%d)))\n", name("hr"), n+r.Intn(2))
	case 2:
		fmt.Fprintf(&out, "%s: Map<String, Iter<Int>> = {\"a\" => [%d, 2] |> Iter.map(fn x: Int -> x + 1)}\n", name("hm"), n)
		fmt.Fprintf(&out, "io.inspect(Map.get(%s, \"a\") |> Option.map(fn it: Iter<Int> -> Iter.to_list(it)))\n", name("hm"))
	case 3:
		fmt.Fprintf(&out, "%s: Result<Unit, TimedOut> = %s\n", name("hc"), []string{"Ok(Unit)", "Err(TimedOut)"}[r.Intn(2)])
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("hc"))
	case 4:
		fmt.Fprintf(&out, "io.inspect(Hashable.hash({a: %d, b: \"x\"}) == Hashable.hash({b: \"x\", a: %d}))\n", n, n+r.Intn(2))
	case 5:
		if g.local {
			break
		}
		g.helpers = append(g.helpers, fmt.Sprintf("fn %s<T>(a: T, b: T) -> Bool where T: Equatable\nEquatable.equal?(a, b)\nend", name("heq")+"?"))
		fmt.Fprintf(&out, "io.inspect(%s((%d, \"x\"), (%d, \"x\")))\n", name("heq")+"?", n, n+r.Intn(2))
		fmt.Fprintf(&out, "io.inspect(Equatable.equal?({a: %d}, {a: %d}))\n", n, n+r.Intn(2))
	default:
		fmt.Fprintf(&out, "fn %s(a: Int, b: Int = %d) -> Int\na * 10 + b\nend\n", name("hd"), n)
		fmt.Fprintf(&out, "%s = fn a: Int, b: Int = %d -> %s(a, b: b)\n", name("hp"), n, name("hd"))
		fmt.Fprintf(&out, "io.inspect(%s(%d))\n", name("hp"), n)
		fmt.Fprintf(&out, "io.inspect(ident(%s)(%d, 1))\n", name("hp"), n)
		fmt.Fprintf(&out, "io.inspect(Some(%s) |> Option.map(fn f: (Int, Int) -> Int -> f(1, 2)))\n", name("hp"))
	}
	out.WriteString("end\n")
	return out.String()
}

// deferBlock writes a block whose lambdas and `Iter.loop` callbacks hold
// `defer`s, each run when its invocation or iteration ends (by its end,
// `return`, `break`, `continue` or `?`), or, at file level, an `equal`
// that compares fields of its own type with `==`.
func (g *gen) deferBlock() string {
	r := g.dfr
	g.fdn++
	name := func(s string) string { return fmt.Sprintf("%s%dd", s, g.fdn) }
	n := r.Intn(5)
	var out strings.Builder
	out.WriteString("begin\n")
	switch r.Intn(6) {
	case 0:
		fmt.Fprintf(&out, "%s = fn x: Int ->\ndefer io.print(\"first %d\")\ndefer io.print(\"second\")\nif x > %d then\nreturn x * 2\nend\nx + 1\nend\n", name("dl"), n, n)
		fmt.Fprintf(&out, "io.inspect(%s(%d) + %s(%d))\n", name("dl"), n, name("dl"), n+1+r.Intn(3))
	case 1:
		fmt.Fprintf(&out, "%s = Iter.loop(%d, fn n ->\ndefer io.print(\"leave\")\nif n == %d then\nreturn n + 2\nend\nif n > %d then\ndefer io.print(\"guard\")\nbreak n * 10\nend\nn + 1\nend)\n", name("dt"), n, n+1, n+2)
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("dt"))
	case 2:
		fmt.Fprintf(&out, "%s = [%d, %d, %d, %d]\n|> Iter.filter(fn x ->\ndefer io.print(\"seen\")\nif x == %d then\ncontinue\nend\nif x > %d then\nbreak\nend\nTrue\nend)\n|> Iter.to_list()\n", name("df"), n, n+1, n+2, n+3, n+1, n+2)
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("df"))
	case 3:
		fmt.Fprintf(&out, "%s = fn x: Int ->\ndefer io.print(\"tried\")\nchecked: Result<Int, String> = if x > %d then Ok(x) else Err(\"low\")\nv = try checked\nOk(v + 1)\nend\n", name("dr"), n)
		fmt.Fprintf(&out, "%s: Result<Int, String> = %s(%d)\n", name("dv"), name("dr"), n+r.Intn(3))
		fmt.Fprintf(&out, "io.inspect(%s)\n", name("dv"))
	case 4:
		fmt.Fprintf(&out, "_ = Iter.loop(0, fn n ->\ndefer io.print(\"leave\")\ncase n\n%d ->\ndefer io.print(\"arm\")\nbreak n\n_ ->\ndefer io.print(\"next\")\nn + 1\nend\nend)\n", n)
	default:
		if g.local {
			break
		}
		g.helpers = append(g.helpers, fmt.Sprintf("enum %s\nLeaf\nNode(%s, Int)\nend\n\n"+
			"impl Equatable for %s\nfn equal?(a: %s, b: %s) -> Bool\ncase (a, b)\n(.Leaf, .Leaf) -> True\n(.Node(l, x), .Node(r, y)) -> x == y and l == r\n_ -> False\nend\nend\nend",
			name("Tr"), name("Tr"), name("Tr"), name("Tr"), name("Tr")))
		leaf := name("Tr") + ".Leaf"
		node := func(k int) string { return fmt.Sprintf("%s.Node(%s.Node(%s, %d), 1)", name("Tr"), name("Tr"), leaf, k) }
		fmt.Fprintf(&out, "io.inspect(%s == %s)\n", node(n), node(n+r.Intn(2)))
		fmt.Fprintf(&out, "io.inspect(%s != %s)\n", leaf, node(n))
	}
	out.WriteString("end\n")
	return out.String()
}

// boolLitFrom is a Bool literal drawn from r.
func (g *gen) boolLitFrom(r *rand.Rand) string {
	return []string{"True", "False"}[r.Intn(2)]
}

// generatedProgram is program i.
func generatedProgram(i int) loweringSeed { return generatedProgramSized(i, 3, 3) }

// generatedProgramSized is program i with up to bindings bindings, each an
// expression up to depth deep. Small sizes make readable reproducers.
func generatedProgramSized(i, bindings, depth int) loweringSeed {
	g := &gen{r: rand.New(rand.NewSource(int64(i))), aux: rand.New(rand.NewSource(int64(i) + 1<<32)),
		div: rand.New(rand.NewSource(int64(i) + 2<<32)), rec: rand.New(rand.NewSource(int64(i) + 3<<32)),
		wrap: rand.New(rand.NewSource(int64(i) + 4<<32)), dyn: rand.New(rand.NewSource(int64(i) + 5<<32)),
		fix:   rand.New(rand.NewSource(int64(i) + 6<<32)),
		itr:   rand.New(rand.NewSource(int64(i) + 11<<32)),
		pat:   rand.New(rand.NewSource(int64(i) + 20<<32)),
		hold:  rand.New(rand.NewSource(int64(i) + 27<<32)),
		dfr:   rand.New(rand.NewSource(int64(i) + 43<<32)),
		leave: rand.New(rand.NewSource(int64(i) + 41<<32)),
		call:  rand.New(rand.NewSource(int64(i) + 7<<32))}
	g.local = g.chance(0.3)
	asTest := g.chance(0.3)
	var body strings.Builder
	sc := []gvar{{"s0", tShape}}
	body.WriteString("s0 = " + g.leaf(tShape, nil) + "\n")
	n := 1 + g.r.Intn(bindings)
	for j := 0; j < n; j++ {
		t := g.typ(2)
		name := fmt.Sprintf("v%d", j+1)
		val := g.expr(t, depth, sc)
		if g.chance(0.4) {
			fmt.Fprintf(&body, "%s: %s = %s\n", name, t, val)
		} else {
			fmt.Fprintf(&body, "%s = %s\n", name, val)
		}
		fmt.Fprintf(&body, "io.inspect(%s)\n", name)
		if g.aux.Intn(3) == 0 {
			body.WriteString(g.stmtBlock(name, t.String(), 0))
		}
		sc = append(sc, gvar{name, t})
		if g.div.Intn(3) == 0 {
			body.WriteString(g.divergingBlock(sc))
		}
		if g.rec.Intn(2) == 0 {
			body.WriteString(g.recursiveCall(sc))
		}
		if g.wrap.Intn(3) == 0 {
			body.WriteString(g.leafDistinctBlock())
		}
		if g.dyn.Intn(3) == 0 {
			body.WriteString(boundedBlock(g.erasedBlock()))
		}
		if g.fix.Intn(3) == 0 {
			body.WriteString(boundedBlock(g.fixedKindBlock()))
		}
		if g.itr.Intn(3) == 0 {
			body.WriteString(boundedBlock(g.iterBlock()))
		}
		if g.pat.Intn(3) == 0 {
			body.WriteString(boundedBlock(g.patternBlock(asTest)))
		}
		if g.call.Intn(3) == 0 {
			body.WriteString(boundedBlock(g.callBlock()))
		}
		if g.hold.Intn(3) == 0 {
			body.WriteString(boundedBlock(g.holdBlock()))
		}
		if g.dfr.Intn(3) == 0 {
			body.WriteString(boundedBlock(g.deferBlock()))
		}
		if g.leave.Intn(3) == 0 {
			body.WriteString(boundedBlock(g.leaveBlock()))
		}
	}
	body.WriteString("io.inspect(s0)\n")
	// One program in four spells its output through an aliased selective
	// import (`import std::io.{inspect as peek}`), called bare and passed as
	// a function value. Decided by i alone, so no other program changes.
	selective := i%4 == 3
	if selective {
		text := strings.ReplaceAll(body.String(), "io.inspect(", "peek(")
		body.Reset()
		body.WriteString(text + "Iter.each([s0], peek)\n")
	}
	if asTest {
		body.WriteString("assert Iter.count([s0]) == 1\n")
	}
	var src strings.Builder
	helpers, localHelpers := genHelpers, ""
	if g.local {
		// A nested fn nothing reads is an error, so only the used ones.
		var used []string
		for _, h := range strings.Split(strings.TrimSpace(genHelpers), "\n\n") {
			name := strings.TrimPrefix(h, "fn ")
			name = name[:strings.IndexByte(name, '<')]
			if uses(body.String(), name) || uses(strings.Join(g.helpers, "\n"), name) {
				used = append(used, h)
			}
		}
		helpers, localHelpers = "", strings.Join(used, "\n\n")+"\n\n"
	}
	src.WriteString(helpers + "\n" + usedRecursiveHelpers(body.String()) + genGenericTypes + "\n" + genDerives + "\n")
	if uses(body.String(), "ItPair") || uses(body.String(), "ItId") {
		src.WriteString(genIterDecls + "\n")
	}
	if !g.local {
		src.WriteString(genPlainTypes + "\n" + genShapeDerive + "\n" + strings.Join(g.helpers, "\n\n") + "\n\n")
	}
	if asTest {
		src.WriteString("test \"generated\"\n")
	} else {
		src.WriteString("fn main()\n")
	}
	if g.local {
		src.WriteString(genPlainTypes + "\n" + genLocalGenericTypes + "\n" + localHelpers + strings.Join(g.helpers, "\n\n") + "\n\n")
	}
	src.WriteString(body.String() + "end\n")
	out := src.String()
	switch {
	case !selective:
		out = "import std::io\n\n" + out
	case uses(out, "io"):
		out = "import std::io\nimport std::io.{inspect as peek}\n\n" + out
	default:
		out = "import std::io.{inspect as peek}\n\n" + out
	}
	// leafDistinctBlock's std types outside the prelude.
	if strings.Contains(out, "Regex`") || strings.Contains(out, "Regex\"") {
		out = "import std::regex.Regex\n" + out
	}
	// fixedKindBlock's Captured.
	if strings.Contains(out, "Captured{") {
		out = "import std::io.Captured\n" + out
	}
	// callBlock's std types outside the prelude.
	if strings.Contains(out, "Task.") {
		out = "import std::tasks.Task\n" + out
	}
	if strings.Contains(out, "Stream.") {
		out = "import std::streams.{Emit, Stream}\n" + out
	}
	// holdBlock's TimedOut.
	if strings.Contains(out, "TimedOut") {
		out = "import std::tasks.TimedOut\n" + out
	}
	if strings.Contains(out, "testing.check") {
		out = "import std::testing\n" + out
	}
	if strings.Contains(out, "impl Literal for") {
		out = "import std::literals.{Fragment, Literal}\n" + out
	}
	if strings.Contains(out, "Duration.seconds(") {
		out = "import std::duration.Duration\n" + out
	}
	if formatted, err := format.Format(out); err == nil {
		out = formatted
	}
	return loweringSeed{name: fmt.Sprintf("gen/%03d", i), src: out}
}

// generatedCount is how many generated programs plain `go test` checks.
const generatedCount = 150

func generatedPrograms() []loweringSeed {
	out := make([]loweringSeed, generatedCount)
	for i := range out {
		out[i] = generatedProgram(i)
	}
	return out
}
