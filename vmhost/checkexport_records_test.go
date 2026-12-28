package vmhost

// What TestCheckExport writes of the checker: how a node, a position, a
// symbol and a type are spelled, and the declarations, bodies, elaboration
// and tree files. Records are written by reflection over
// analysis.FileDecls and analysis.FileBodies, so a table added to either is
// exported with no change here. exportReadme describes the result.

import (
	"bytes"
	"encoding/json"
	"fmt"
	goast "go/ast"
	"go/build"
	"go/constant"
	goparser "go/parser"
	gotoken "go/token"
	gotypes "go/types"
	"path/filepath"
	"reflect"
	"slices"
	"sort"
	"strconv"
	"strings"
	"unsafe"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
	"github.com/nomi-language/nomi/internal/frontend"
)

// exFile is one source file the rows name.
type exFile struct {
	// name is the file as the export spells it, path as the checker does.
	name, path string
	src        string
	starts     []int // the byte offset of each line
	nodes      []ast.Node
	fa         *analysis.FileAnalysis
	// extras are the trees no written declaration holds: those a record
	// names that the file's nodes do not reach.
	extras []ast.Node
}

func newExFile(name, path, src string, nodes []ast.Node, fa *analysis.FileAnalysis) *exFile {
	f := &exFile{name: name, path: path, src: src, nodes: nodes, fa: fa, starts: []int{0}}
	for i := 0; i < len(src); i++ {
		if src[i] == '\n' {
			f.starts = append(f.starts, i+1)
		}
	}
	return f
}

// offset is the byte offset of a 1-based line and byte column.
func (f *exFile) offset(line, col int) (int, bool) {
	if line < 1 || line > len(f.starts) || col < 1 {
		return 0, false
	}
	at := f.starts[line-1] + col - 1
	return at, at <= len(f.src)
}

// exDecl is what a symbol and an import's copy of it share. A function's
// parameters hold its node too.
type exDecl struct {
	node ast.Node
	kind analysis.SymbolKind
	name string
}

func declOf(s *analysis.Symbol) exDecl { return exDecl{s.Node, s.Kind, s.Name} }

type exPos struct {
	file      *exFile
	line, col int
}

// exKeys spells the nodes, positions and symbols of one program's files, and
// through std those of the standard library's.
type exKeys struct {
	std     *exKeys
	files   map[string]*exFile
	nodes   map[ast.Node]string
	derived map[exPos]string // a synthesized position's node
	// homes is the file that defines each symbol, which a symbol of std's
	// does not say.
	homes map[*analysis.Symbol]*exFile
	decls map[exDecl]*analysis.Symbol // the symbol each declaration defines
	seen  map[string]int
	// clean strips this machine's directories from a text.
	clean func(string) string
	// unplaced counts the entries keyed by a node or a position that no tree
	// and no record holds, by the table or row they were left out of.
	unplaced map[string]int
	schema   *exSchema
	// prelude makes the name rows those of the names the prelude binds.
	prelude bool
}

func newExKeys(std *exKeys, schema *exSchema, clean func(string) string) *exKeys {
	return &exKeys{std: std, files: map[string]*exFile{}, nodes: map[ast.Node]string{}, derived: map[exPos]string{},
		homes: map[*analysis.Symbol]*exFile{}, decls: map[exDecl]*analysis.Symbol{}, seen: map[string]int{}, clean: clean, unplaced: map[string]int{}, schema: schema}
}

func (k *exKeys) file(path string) *exFile {
	if f := k.files[path]; f != nil {
		return f
	}
	if k.std != nil {
		return k.std.file(path)
	}
	return nil
}

func (k *exKeys) node(n ast.Node) (string, bool) {
	key, ok := k.nodes[n]
	if !ok && k.std != nil {
		return k.std.node(n)
	}
	return key, ok
}

// unique is key, with `#2`, `#3` after it for the later nodes it names.
func (k *exKeys) unique(key string) string {
	k.seen[key]++
	if n := k.seen[key]; n > 1 {
		return key + "#" + strconv.Itoa(n)
	}
	return key
}

// addFile keys f's nodes: the ones its text wrote first, by their spans, and
// then the declarations the checker made.
func (k *exKeys) addFile(f *exFile) {
	k.files[f.path] = f
	for _, s := range f.fa.Definitions {
		if s != nil && s.Resolved == nil {
			k.homes[s] = f
			if s.Node != nil {
				k.decls[declOf(s)] = s
			}
		}
	}
	var made []ast.Node
	for _, n := range f.nodes {
		if _, ok := writtenSpan(f, n); ok {
			k.add(f, n, "")
		} else {
			made = append(made, n)
		}
	}
	for _, n := range made {
		k.add(f, n, k.unique(f.name+":~"+madeLabel(n)))
	}
}

// madeLabel names a declaration the checker made by what it declares.
func madeLabel(n ast.Node) string {
	text := func(t ast.TypeExpr) string {
		if ast.IsNilNode(t) {
			return ""
		}
		return t.TypeString()
	}
	switch n := n.(type) {
	case *ast.ImplBlock:
		if ast.IsNilNode(n.Interface) {
			return "impl " + text(n.Receiver)
		}
		return "impl " + text(n.Interface) + " for " + text(n.Receiver)
	case *ast.FuncDef:
		return "fn " + n.Name
	case *ast.OnceBinding:
		return "once " + n.Name
	case *ast.ImportStmt:
		return "import"
	}
	return n.NodeType()
}

// home is the symbol that defines what s names, and the file it is in: the
// one that says so, the one whose definitions hold it, or, for a copy an
// import made of a declaration of std's, the one its declaration defines.
func (k *exKeys) home(s *analysis.Symbol) (*analysis.Symbol, *exFile) {
	for _, path := range []string{s.Pos.File, s.SourceFile} {
		if path != "" {
			return s, k.file(path)
		}
	}
	for in := k; in != nil; in = in.std {
		if f := in.homes[s]; f != nil {
			return s, f
		}
		if d := in.decls[declOf(s)]; s.Node != nil && d != nil {
			return d, in.homes[d]
		}
		if s.Kind == analysis.SymbolModule && s.ModuleScope != nil {
			for _, f := range in.files {
				if f.fa.ModuleScope == s.ModuleScope {
					return s, f
				}
			}
		}
	}
	return s, nil
}

// writtenSpan is where n is in f's text, or false for a node the checker
// made: `start-end` for one the parser gives a span (a declaration, a type),
// and `start`, its own line and column, for any other.
func writtenSpan(f *exFile, n ast.Node) (string, bool) {
	h, ok := n.(ast.HasSpan)
	if !ok {
		return "", false
	}
	s := h.GetSpan()
	if analysis.IsSynthesizedLine(s.StartLine) || analysis.IsSynthesizedLine(n.LineNum()) {
		return "", false
	}
	if s == (ast.Span{}) {
		col := reflect.ValueOf(n).Elem().FieldByName("Col")
		if !col.IsValid() {
			return "", false
		}
		start, ok := f.offset(n.LineNum(), int(col.Int()))
		return strconv.Itoa(start), ok
	}
	start, ok := f.offset(s.StartLine, s.StartCol)
	end, ok2 := f.offset(s.EndLine, s.EndCol)
	if !ok || !ok2 || end < start {
		return "", false
	}
	return fmt.Sprintf("%d-%d", start, end), true
}

// add keys n and the nodes under it. path, when set, is where n is under a
// node the checker made, and every node below is keyed by its place there.
func (k *exKeys) add(f *exFile, n ast.Node, path string) {
	if _, ok := k.node(n); ok {
		return
	}
	var key string
	if span, ok := writtenSpan(f, n); ok && path == "" {
		key = k.unique(f.name + ":" + span + ":" + n.NodeType())
	} else {
		key = path + ":" + n.NodeType()
	}
	k.nodes[n] = key
	k.addDerived(f, reflect.ValueOf(n).Elem(), key)
	i := 0
	ast.Children(n, func(c ast.Node) {
		under := ""
		if path != "" {
			under = path + "/" + strconv.Itoa(i)
		} else if _, ok := writtenSpan(f, c); !ok {
			under = key + "/" + strconv.Itoa(i)
		}
		i++
		k.add(f, c, under)
	})
	for _, h := range hiddenNodes(n) {
		if !ast.IsNilNode(h.node) {
			k.add(f, h.node, key+"."+h.field)
		}
	}
}

type hiddenNode struct {
	field string
	node  ast.Node
}

// hiddenNodes are the trees n keeps in fields other packages cannot name,
// which ast.Children does not visit: the calls an `Html` literal expands to.
func hiddenNodes(n ast.Node) []hiddenNode {
	var out []hiddenNode
	v := reflect.ValueOf(n).Elem()
	for i := 0; i < v.NumField(); i++ {
		if sf := v.Type().Field(i); !sf.IsExported() && sf.Type == exNodeOf {
			if c, _ := readable(v.Field(i)).Interface().(ast.Node); c != nil {
				out = append(out, hiddenNode{sf.Name, c})
			}
		}
	}
	return out
}

// noText reports whether a position is one the checker made up: a line of the
// synthesized band, or a column no line has.
func noText(line, col int) bool { return analysis.IsSynthesizedLine(line) || col < 1 }

// addDerived notes the made-up positions n holds: each pair of its fields
// named <X>Line and <X>Col, and those of the parts it holds that are not
// nodes, a parameter's among them.
func (k *exKeys) addDerived(f *exFile, v reflect.Value, key string) {
	t := v.Type()
	for i := 0; i < t.NumField(); i++ {
		sf := t.Field(i)
		if !sf.IsExported() || exNoTree[sf.Type.String()] {
			continue
		}
		if v := v.Field(i); sf.Type.Kind() == reflect.Slice && sf.Type.Elem().Kind() == reflect.Struct &&
			!reflect.PointerTo(sf.Type.Elem()).Implements(exNodeOf) {
			for j := 0; j < v.Len(); j++ {
				k.addDerived(f, v.Index(j), fmt.Sprintf("%s.%s.%d", key, sf.Name, j))
			}
			continue
		}
		prefix, ok := strings.CutSuffix(sf.Name, "Col")
		if !ok || sf.Type.Kind() != reflect.Int || v.Field(i).Int() == 0 {
			continue
		}
		// An enum pattern's binding has a column and stands on its line.
		line := v.FieldByName(prefix + "Line")
		if !line.IsValid() {
			line = v.FieldByName("Line")
		}
		if !line.IsValid() || !noText(int(line.Int()), int(v.Field(i).Int())) {
			continue
		}
		at := exPos{f, int(line.Int()), int(v.Field(i).Int())}
		if _, taken := k.derived[at]; !taken {
			if prefix != "" {
				prefix = "." + prefix
			}
			k.derived[at] = key + prefix
		}
	}
}

// dropped reports whether pos is where a call stood that the checker made to
// try a subtype's rule and gave up on: nothing it recorded holds the call.
func (k *exKeys) dropped(f *exFile, pos analysis.Pos) bool {
	if pos.Line < 1 || pos.Col > 0 {
		return false
	}
	_, held := k.derivedAt(exPos{f, pos.Line, pos.Col})
	return !held
}

func (k *exKeys) derivedAt(at exPos) (string, bool) {
	key, ok := k.derived[at]
	if !ok && k.std != nil {
		return k.std.derivedAt(at)
	}
	return key, ok
}

// position spells a position: `<file>:<start>-<end>`, the end of the name
// written there, or the key of the node a synthesized one belongs to. in is
// the file of a position that names none, and what is counted as where an
// unplaced one was met.
func (k *exKeys) position(in *exFile, path string, line, col int, what string) string {
	f := in
	if path != "" {
		f = k.file(path)
	}
	if line == 0 && f != nil {
		return f.name
	}
	if f != nil && noText(line, col) {
		if key, ok := k.derivedAt(exPos{f, line, col}); ok {
			return key
		}
	} else if f != nil {
		if start, ok := f.offset(line, col); ok {
			end := start
			for end < len(f.src) && (f.src[end] == '_' || f.src[end] >= '0' && f.src[end] <= '9' ||
				f.src[end] >= 'a' && f.src[end] <= 'z' || f.src[end] >= 'A' && f.src[end] <= 'Z') {
				end++
			}
			if end > start && end < len(f.src) && f.src[end] == '?' {
				end++
			}
			return fmt.Sprintf("%s:%d-%d", f.name, start, end)
		}
	}
	k.unplaced[what]++
	name := k.clean(path)
	if f != nil {
		name = f.name
	}
	return fmt.Sprintf("%s:?%d:%d", name, line, col)
}

// --- types --------------------------------------------------------------------

// typeText is t in the export's one spelling of a type. each, when set, is
// called with every type parameter met.
func typeText(t analysis.Type, each func(*analysis.TypeParam_)) string {
	var b strings.Builder
	writeType(&b, t, each, 0)
	return b.String()
}

func writeType(b *strings.Builder, t analysis.Type, each func(*analysis.TypeParam_), depth int) {
	if depth > 60 {
		panic("checkexport: a type has no end: " + b.String()[:200])
	}
	list := func(open string, ts []analysis.Type, end string) {
		b.WriteString(open)
		for i, e := range ts {
			if i > 0 {
				b.WriteString(", ")
			}
			writeType(b, e, each, depth+1)
		}
		b.WriteString(end)
	}
	named := func(origin, name string, args []analysis.Type) {
		if origin != "" {
			b.WriteString(origin + "::")
		}
		b.WriteString(name)
		if len(args) > 0 {
			list("<", args, ">")
		}
	}
	param := func(p *analysis.TypeParam_) {
		if each != nil {
			each(p)
		}
		b.WriteString("'" + p.Name_)
	}
	ifaces := func(is []*analysis.InterfaceType) {
		for i, m := range is {
			if i > 0 {
				b.WriteString(" + ")
			}
			writeType(b, m, each, depth+1)
		}
	}
	if t == nil || reflect.ValueOf(t).IsNil() {
		b.WriteString("_")
		return
	}
	switch t := t.(type) {
	case *analysis.PrimitiveType:
		named(t.Origin, t.Name_, nil)
	case *analysis.StructType:
		named(t.Origin, t.Name, t.TypeArgs)
	case *analysis.EnumType:
		named(t.Origin, t.Name, t.TypeArgs)
	case *analysis.DistinctType:
		named(t.Origin, t.Name, t.TypeArgs)
	case *analysis.InterfaceType:
		b.WriteString("dyn ")
		named(t.Origin, t.Name, t.TypeArgs)
	case *analysis.FuncType:
		b.WriteString("fn")
		if t.DefaultCount > 0 {
			fmt.Fprintf(b, "[%d]", t.DefaultCount)
		}
		list("(", t.Params, ") -> ")
		writeType(b, t.Return, each, depth+1)
		for i, w := range t.WhereBounds {
			if i == 0 {
				b.WriteString(" where {")
			} else {
				b.WriteString(", ")
			}
			param(w.Param)
			b.WriteString(": ")
			ifaces(w.Bounds)
			if i == len(t.WhereBounds)-1 {
				b.WriteString("}")
			}
		}
	case *analysis.TupleType:
		list("(", t.Elems, ")")
	case *analysis.ListType:
		list("List<", []analysis.Type{t.Elem}, ">")
	case *analysis.MapType:
		list("Map<", []analysis.Type{t.Key, t.Val}, ">")
	case *analysis.AnonStructType:
		b.WriteString("{")
		for i, f := range t.Fields {
			if i > 0 {
				b.WriteString(", ")
			}
			b.WriteString(f.Name + ": ")
			writeType(b, f.Type, each, depth+1)
		}
		b.WriteString("}")
	case *analysis.TypeParam_:
		param(t)
	case *analysis.AliasTemplate:
		b.WriteString("alias " + t.Name + "<")
		for i, p := range t.Params {
			if i > 0 {
				b.WriteString(", ")
			}
			param(p)
		}
		b.WriteString("> = ")
		writeType(b, t.Target, each, depth+1)
	case *analysis.ConjunctionType:
		b.WriteString("(")
		ifaces(t.Members)
		b.WriteString(")")
	case *analysis.TypeVar:
		switch {
		case t.Resolved != nil:
			writeType(b, t.Resolved, each, depth+1)
		case t.Closed != nil:
			writeType(b, t.Closed, each, depth+1)
		default:
			b.WriteString("?")
		}
	case *analysis.PartialType:
		list("partial<", []analysis.Type{t.Inner}, ">")
	default:
		panic(fmt.Sprintf("checkexport: no spelling for a %T", t))
	}
}

// --- records --------------------------------------------------------------------

// The types a record spells as one text, whatever holds them.
var (
	exTypeOf      = reflect.TypeOf((*analysis.Type)(nil)).Elem()
	exNodeOf      = reflect.TypeOf((*ast.Node)(nil)).Elem()
	exSymbolOf    = reflect.TypeOf((*analysis.Symbol)(nil))
	exParamOf     = reflect.TypeOf((*analysis.TypeParam_)(nil))
	exFileOf      = reflect.TypeOf((*analysis.FileAnalysis)(nil))
	exScopeOf     = reflect.TypeOf((*analysis.Scope)(nil))
	exPosOf       = reflect.TypeOf(analysis.Pos{})
	exRecordingOf = reflect.TypeOf(analysis.Recording{})
	exSpanOf      = reflect.TypeOf(ast.Span{})
)

// exRow writes one JSON object, or a part of one.
type exRow struct {
	k *exKeys
	f *exFile
	bytes.Buffer
	// what names the table or row being written, and base the node a tree
	// only this record holds is keyed under.
	what, base string
	depth      int
}

// text writes s as JSON, with this machine's directories spelled out of it.
func (r *exRow) text(s string) {
	enc := json.NewEncoder(&r.Buffer)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(s); err != nil {
		panic(err)
	}
	r.Truncate(r.Len() - 1)
}

// put writes a field of the object open in r.
func (r *exRow) put(name, value string) {
	r.name(name)
	r.text(value)
}

func (r *exRow) name(name string) {
	if b := r.Bytes(); b[len(b)-1] != '{' {
		r.WriteByte(',')
	}
	r.text(name)
	r.WriteByte(':')
}

// readable is v, held where the fields Go hides can be read.
func readable(v reflect.Value) reflect.Value {
	if v.CanAddr() {
		return reflect.NewAt(v.Type(), unsafe.Pointer(v.UnsafeAddr())).Elem()
	}
	c := reflect.New(v.Type()).Elem()
	c.Set(v)
	return c
}

// value writes v: a type, a node, a position or a symbol as its text, and
// anything else as JSON with Go's field names, a field with its zero value
// left out.
func (r *exRow) value(v reflect.Value) {
	if r.depth++; r.depth > 24 {
		panic("checkexport: " + r.what + " holds a value with no end")
	}
	defer func() { r.depth-- }()
	t := v.Type()
	switch {
	case t == exParamOf:
		if v.IsNil() {
			r.WriteString("null")
			return
		}
		r.object(v.Elem())
		return
	case t.Implements(exTypeOf):
		if (v.Kind() == reflect.Interface || v.Kind() == reflect.Pointer) && v.IsNil() {
			r.WriteString("null")
			return
		}
		r.text(typeText(v.Interface().(analysis.Type), nil))
		return
	case t.Implements(exNodeOf):
		if v.IsNil() {
			r.WriteString("null")
			return
		}
		r.text(r.nodeKey(v.Interface().(ast.Node)))
		return
	case t == exSymbolOf:
		if v.IsNil() {
			r.WriteString("null")
			return
		}
		r.symbol(v.Interface().(*analysis.Symbol))
		return
	case t == exFileOf:
		if v.IsNil() {
			r.WriteString("null")
			return
		}
		r.text(r.k.position(r.f, v.Interface().(*analysis.FileAnalysis).FilePath, 0, 0, r.what))
		return
	case t == exScopeOf:
		s := v.Interface().(*analysis.Scope)
		r.text(fmt.Sprintf("%d:%d-%d:%d", s.Start.Line, s.Start.Col, s.End.Line, s.End.Col))
		return
	case t == exPosOf:
		p := v.Interface().(analysis.Pos)
		r.text(r.k.position(r.f, p.File, p.Line, p.Col, r.what))
		return
	case t == exSpanOf:
		s := v.Interface().(ast.Span)
		r.text(fmt.Sprintf("%d:%d-%d:%d", s.StartLine, s.StartCol, s.EndLine, s.EndCol))
		return
	}
	switch v.Kind() {
	case reflect.Bool:
		r.WriteString(strconv.FormatBool(v.Bool()))
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64,
		reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64:
		if name, ok := r.k.schema.constant(v); ok {
			r.text(name)
		} else {
			fmt.Fprintf(r, "%v", v)
		}
	case reflect.Float32, reflect.Float64:
		r.text(strconv.FormatFloat(v.Float(), 'g', -1, 64))
	case reflect.String:
		r.text(r.k.clean(v.String()))
	case reflect.Interface, reflect.Pointer:
		if v.IsNil() {
			r.WriteString("null")
		} else if v.Elem().Kind() == reflect.Struct {
			r.object(v.Elem())
		} else {
			r.value(v.Elem())
		}
	case reflect.Slice, reflect.Array:
		items := make([]string, v.Len())
		start := r.Len()
		for i := range items {
			r.value(v.Index(i))
			items[i] = string(r.Bytes()[start:])
			r.Truncate(start)
		}
		if t.Elem() == exRecordingOf {
			// The checker appends these as it walks a map.
			sort.Strings(items)
		}
		r.WriteString("[" + strings.Join(items, ",") + "]")
	case reflect.Map:
		type entry struct {
			key   string
			value reflect.Value
		}
		var entries []entry
		for it := v.MapRange(); it.Next(); {
			entries = append(entries, entry{r.k.keyText(r.f, it.Key(), r.what), it.Value()})
		}
		sort.SliceStable(entries, func(i, j int) bool { return entries[i].key < entries[j].key })
		r.WriteByte('{')
		for _, e := range entries {
			r.name(e.key)
			r.value(e.value)
		}
		r.WriteByte('}')
	case reflect.Struct:
		r.object(v)
	default:
		panic(fmt.Sprintf("checkexport: %s holds a %s", r.what, v.Type()))
	}
}

// keyText is a map key's text, "" for a node no file holds.
func (k *exKeys) keyText(f *exFile, v reflect.Value, what string) string {
	if v.Kind() == reflect.Interface {
		v = v.Elem()
	}
	switch key := v.Interface().(type) {
	case ast.Node:
		s, _ := k.node(key)
		return s
	case analysis.Pos:
		return k.position(f, key.File, key.Line, key.Col, what)
	case string:
		return k.clean(key)
	}
	panic(fmt.Sprintf("checkexport: %s is keyed by a %s", what, v.Type()))
}

// object writes a struct's fields that are not zero.
func (r *exRow) object(v reflect.Value) {
	r.k.schema.note(v.Type())
	v = readable(v)
	r.WriteByte('{')
	for i := 0; i < v.NumField(); i++ {
		f := readable(v.Field(i))
		if f.IsZero() || exNoRecord[v.Type().Field(i).Type.String()] {
			continue
		}
		r.name(v.Type().Field(i).Name)
		r.value(f)
	}
	r.WriteByte('}')
}

// exNoRecord are the field types a record leaves out: a declaration's link to
// what will build it on first use.
var exNoRecord = map[string]bool{"*analysis.unbuiltDecl": true}

// nodeKey is n's key. A tree only this record holds is keyed under it and
// written with the file's extras.
func (r *exRow) nodeKey(n ast.Node) string {
	if key, ok := r.k.node(n); ok {
		return key
	}
	if r.base == "" {
		r.k.unplaced[r.what]++
		return "?:" + n.NodeType()
	}
	r.k.add(r.f, n, r.k.unique(r.base))
	r.f.extras = append(r.f.extras, n)
	key, _ := r.k.node(n)
	return key
}

// symbol writes what s names: its kind, its name and where it is declared.
func (r *exRow) symbol(s *analysis.Symbol) {
	for s.Resolved != nil {
		s = s.Resolved
	}
	kind, _ := r.k.schema.constant(reflect.ValueOf(s.Kind))
	r.WriteByte('{')
	r.put("kind", kind)
	r.put("name", s.Name)
	if d, home := r.k.home(s); home != nil && s.Kind == analysis.SymbolModule {
		// A module's position is its import's.
		r.put("at", home.name)
	} else if home != nil {
		r.put("at", r.k.position(home, "", d.Pos.Line, d.Pos.Col, r.what+" symbol"))
	} else if s.Pos.Line != 0 {
		// The checker's symbol of a field does not say its file.
		r.put("at", fmt.Sprintf("?:%d:%d", s.Pos.Line, s.Pos.Col))
	}
	r.WriteByte('}')
}

// row starts a row of kind in the file f, for the table or row named what.
func (k *exKeys) row(f *exFile, what string) *exRow {
	r := &exRow{k: k, f: f, what: what}
	r.WriteByte('{')
	return r
}

// tables is each table of v (an analysis.FileDecls or FileBodies) but those
// in skip, a row an entry, sorted by key within the table. A table keyed by a
// node that only another table's record holds is written once that record is.
func (k *exKeys) tables(f *exFile, v reflect.Value, skip map[string]bool) []string {
	type table struct {
		name  string
		value reflect.Value
		rows  map[string]string
	}
	var ts []*table
	for i := 0; i < v.NumField(); i++ {
		sf := v.Type().Field(i)
		if sf.IsExported() && !skip[sf.Name] {
			k.schema.noteField(v.Type(), sf.Name)
			ts = append(ts, &table{sf.Name, v.Field(i), map[string]string{}})
		}
	}
	var out []string
	write := func(t *table, key string, value reflect.Value) {
		if _, done := t.rows[key]; done && key != "" {
			return
		}
		r := k.row(f, t.name)
		r.put("table", t.name)
		if key != "" {
			r.put("at", key)
			r.base = key + "." + t.name
		}
		r.name("value")
		r.value(value)
		r.WriteByte('}')
		t.rows[key] = r.String()
	}
	for before := -1; before != len(k.nodes); {
		before = len(k.nodes)
		for _, t := range ts {
			switch {
			case t.value.Kind() != reflect.Map:
				if len(t.rows) == 0 && !t.value.IsZero() {
					write(t, "", t.value)
				}
				continue
			}
			entries := map[string]reflect.Value{}
			for it := t.value.MapRange(); it.Next(); {
				if key := k.keyText(f, it.Key(), t.name); key != "" {
					entries[key] = it.Value()
				}
			}
			keys := make([]string, 0, len(entries))
			for key := range entries {
				keys = append(keys, key)
			}
			sort.Strings(keys)
			for _, key := range keys {
				write(t, key, entries[key])
			}
		}
	}
	for _, t := range ts {
		if t.value.Kind() == reflect.Map {
			if lost := t.value.Len() - len(t.rows); lost > 0 {
				k.unplaced[t.name] += lost
			}
		}
		keys := make([]string, 0, len(t.rows))
		for key := range t.rows {
			keys = append(keys, key)
		}
		sort.Strings(keys)
		for _, key := range keys {
			out = append(out, t.rows[key])
		}
	}
	return out
}

// The tables of an analysis written elsewhere: with the diagnostics, as rows
// of their own, or not at all since the file's name says it.
var (
	exNotDeclTables = map[string]bool{"ModuleScope": true, "FilePath": true, "BootErrors": true}
	exNotBodyTables = map[string]bool{"References": true, "Definitions": true, "ExprTypes": true, "TypeErrors": true}
)

// fromPrelude reports whether line is a prelude import's, which the front end
// gives every file outside std: a fact of the prelude and not of the file, so
// the rows leave out what it binds (prelude.jsonl holds that).
func fromPrelude(line int) bool { return analysis.IsPreludeImport(&ast.ImportStmt{Line: line}) }

// declarations is f's rows of declarations.jsonl.
func (k *exKeys) declarations(f *exFile, entry bool) []string {
	var out []string
	add := func(r *exRow) {
		r.WriteByte('}')
		out = append(out, r.String())
	}
	if s := f.fa.ModuleScope; s != nil {
		given := map[*analysis.Symbol]bool{}
		for pos, sym := range f.fa.Definitions {
			given[sym] = fromPrelude(pos.Line)
		}
		for _, name := range sortedKeys(s.Symbols) {
			sym := s.Symbols[name]
			if given[sym] != k.prelude {
				continue
			}
			r := k.row(f, "name row")
			r.put("row", "name")
			r.put("file", f.name)
			r.put("name", name)
			r.name("means")
			r.symbol(sym)
			r.put("visibility", sym.Visibility.String())
			if sym.Type != nil {
				r.put("type", typeText(sym.Type, nil))
			}
			add(r)
		}
	}
	for _, d := range k.definitions(f) {
		if row, ok := exDeclRows[d.sym.Kind]; ok {
			r := k.row(f, row+" row")
			r.put("row", row)
			r.put("at", d.at)
			r.put("name", d.sym.Name)
			r.put("visibility", d.sym.Visibility.String())
			for _, x := range [][2]string{{"of", d.sym.OwningType}, {"interface", d.sym.OwningInterface}, {"implements", d.sym.ImplInterface}} {
				if x[1] != "" {
					r.put(x[0], x[1])
				}
			}
			r.what = d.sym.Name
			r.declared(d.sym)
			add(r)
		}
	}
	out = append(out, k.tables(f, reflect.ValueOf(&f.fa.FileDecls).Elem(), exNotDeclTables)...)
	if p := f.fa.Program(); entry && p != nil {
		r := k.row(f, "program row")
		r.put("row", "program")
		r.name("app_types")
		r.value(reflect.ValueOf(p.AppTypes))
		r.name("boot_functions")
		r.value(reflect.ValueOf(p.BootFunctions))
		r.name("scoped_function_files")
		r.value(reflect.ValueOf(p.ScopedFunctionFiles))
		add(r)
	}
	return out
}

// exDeclRows are the kinds of symbol that are declarations, and the row each
// is written as.
var exDeclRows = map[analysis.SymbolKind]string{
	analysis.SymbolFunction: "function", analysis.SymbolInterfaceMethod: "function",
	analysis.SymbolStruct: "type", analysis.SymbolEnum: "type", analysis.SymbolType: "type",
	analysis.SymbolTypeAlias: "type", analysis.SymbolInterface: "type", analysis.SymbolOnce: "once",
}

type exDefinition struct {
	at  string
	sym *analysis.Symbol
}

// definitions is what f defines, by position.
func (k *exKeys) definitions(f *exFile) []exDefinition {
	out := make([]exDefinition, 0, len(f.fa.Definitions))
	for pos, sym := range f.fa.Definitions {
		if sym != nil && !fromPrelude(pos.Line) {
			out = append(out, exDefinition{k.position(f, pos.File, pos.Line, pos.Col, "def row"), sym})
		}
	}
	slices.SortFunc(out, func(a, b exDefinition) int { return strings.Compare(a.at+"\x00"+a.sym.Name, b.at+"\x00"+b.sym.Name) })
	return out
}

// declared writes s's type, its type parameters' bounds, and for a type what
// it is made of.
func (r *exRow) declared(s *analysis.Symbol) {
	if s.Opaque {
		r.name("opaque")
		r.WriteString("true")
	}
	if s.ParamNames != nil {
		r.name("params")
		r.value(reflect.ValueOf(s.ParamNames))
	}
	if s.Type == nil {
		return
	}
	var params []*analysis.TypeParam_
	r.put("type", typeText(s.Type, func(p *analysis.TypeParam_) {
		if !slices.Contains(params, p) {
			params = append(params, p)
		}
	}))
	if _, isFunc := s.Type.(*analysis.FuncType); isFunc && len(params) > 0 {
		r.name("type_params")
		r.value(reflect.ValueOf(params))
	}
	if exDeclRows[s.Kind] == "type" {
		if v := reflect.ValueOf(s.Type); v.Kind() == reflect.Pointer && !v.IsNil() {
			r.name("definition")
			r.object(v.Elem())
		}
	}
}

// bodies is f's rows of bodies.jsonl: what each name defines and refers to,
// and each expression's type.
func (k *exKeys) bodies(f *exFile) []string {
	var out []string
	for _, d := range k.definitions(f) {
		r := k.row(f, "def row")
		r.put("row", "def")
		r.put("at", d.at)
		kind, _ := k.schema.constant(reflect.ValueOf(d.sym.Kind))
		r.put("kind", kind)
		r.put("name", d.sym.Name)
		if d.sym.Type != nil {
			r.put("type", typeText(d.sym.Type, nil))
		}
		r.WriteByte('}')
		out = append(out, r.String())
	}
	var refs, exprs []string
	for pos, sym := range f.fa.References {
		if sym == nil || exEditorKinds[sym.Kind] || fromPrelude(pos.Line) {
			continue
		}
		if k.dropped(f, pos) {
			k.unplaced["ref row"]++
			continue
		}
		r := k.row(f, "ref row")
		r.put("row", "ref")
		r.put("at", k.position(f, pos.File, pos.Line, pos.Col, "ref row"))
		r.name("means")
		r.symbol(sym)
		if sym.Type != nil {
			r.put("type", typeText(sym.Type, nil))
		}
		r.WriteByte('}')
		refs = append(refs, r.String())
	}
	sort.Strings(refs)
	for n, t := range f.fa.ExprTypes {
		key, ok := k.node(n)
		if !ok {
			k.unplaced["ExprTypes"]++
			continue
		}
		r := k.row(f, "expr row")
		r.put("row", "expr")
		r.put("at", key)
		r.put("type", typeText(t, nil))
		r.WriteByte('}')
		exprs = append(exprs, r.String())
	}
	sort.Strings(exprs)
	return append(append(out, refs...), exprs...)
}

// exEditorKinds are the symbols References holds for an editor's hover at a
// place that names nothing. What the builder reads of them is a Sites row.
var exEditorKinds = map[analysis.SymbolKind]bool{
	analysis.SymbolArgHint: true, analysis.SymbolAssertion: true, analysis.SymbolTestSetup: true,
	analysis.SymbolTestDecl: true, analysis.SymbolTryOp: true, analysis.SymbolControlFlow: true,
	analysis.SymbolImplKeyword: true, analysis.SymbolLiteral: true,
}

// exSiteFields are the fields of a reference's symbol that say what the
// checker decided at that use, beside what the name means.
var exSiteFields = []string{"CallType", "CallTypeArgs", "CallInterface", "CallReceiver", "VariantType", "DispatchImpl",
	"DispatchReceiver", "ReturnSelf", "AppFieldOf", "Undeclared", "OwningType", "OwningInterface", "ImplInterface",
	"IsImplMethod", "TryOp", "Assertion"}

// elaboration is f's rows of elaboration.jsonl: the checker's tables, then a
// Sites row for each reference that decides something.
func (k *exKeys) elaboration(f *exFile) []string {
	out := k.tables(f, reflect.ValueOf(&f.fa.FileBodies).Elem(), exNotBodyTables)
	sites := map[string]*analysis.Symbol{}
	for pos, sym := range f.fa.References {
		if sym != nil && !fromPrelude(pos.Line) && !k.dropped(f, pos) {
			sites[k.position(f, pos.File, pos.Line, pos.Col, "Sites")] = sym
		}
	}
	for _, at := range sortedKeys(sites) {
		r := k.row(f, "Sites")
		r.put("table", "Sites")
		r.put("at", at)
		r.base = at + ".Sites"
		r.name("value")
		r.WriteByte('{')
		empty := r.Len()
		v := reflect.ValueOf(sites[at]).Elem()
		for _, name := range exSiteFields {
			if field := v.FieldByName(name); !field.IsZero() {
				r.name(name)
				r.value(field)
			}
		}
		if r.Len() > empty {
			r.WriteString("}}")
			out = append(out, r.String())
		}
	}
	return out
}

// sortedInts is m's keys in order.
func sortedInts[V any](m map[int64]V) []int64 {
	keys := make([]int64, 0, len(m))
	for k := range m {
		keys = append(keys, k)
	}
	slices.Sort(keys)
	return keys
}

// sortedKeys is m's keys in order.
func sortedKeys[V any](m map[string]V) []string {
	keys := make([]string, 0, len(m))
	for k := range m {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	return keys
}

// --- the tree --------------------------------------------------------------------

// tree is f's rows of tree.jsonl: each declaration as the checks left it, the
// ones they made and the trees only a record holds among them.
func (k *exKeys) tree(f *exFile) []string {
	var out []string
	write := func(n ast.Node) {
		r := k.row(f, "tree")
		r.Reset()
		r.treeNode(n)
		out = append(out, r.String())
	}
	for _, n := range f.nodes {
		write(n)
	}
	for i := 0; i < len(f.extras); i++ {
		write(f.extras[i])
	}
	return out
}

// texts is how `nomi fmt` writes each node whose text the builder puts in a
// function: the operand of a `dbg`, a `try`, a `must`, the stages of a pipe,
// what an assertion shows of its subject, a binding's value (which an
// assertion on the name shows), a table of subtests and a typed literal. What a
// `must` shows of its operand is a row of its own, under `must`, and so are
// the text around a literal an assertion's report leaves out, under `before`
// and `after`, what a `phrase`, a `noun` and an `embed` declare, under `made`,
// and why a `host fn` of the program cannot cross as JSON, or nothing, under
// `host`.
// The body of a test has what a runner is told of it, under `cases`.
func (k *exKeys) texts(f *exFile) []string {
	out := k.cases(f)
	type field struct {
		n    ast.Node
		name string
	}
	done := map[field]bool{}
	put := func(n ast.Node, name string, text func() string) {
		if ast.IsNilNode(n) || done[field{n, name}] {
			return
		}
		done[field{n, name}] = true
		key, ok := k.node(n)
		if !ok {
			return
		}
		r := k.row(f, "texts")
		r.Reset()
		r.put0("at", key)
		r.put(name, text())
		r.WriteByte('}')
		out = append(out, r.String())
	}
	write := func(n ast.Node) { put(n, "text", func() string { return format.RenderNode(n) }) }
	// The report of an assertion leaves out a `"""` literal in it, and shows
	// the text before and after.
	around := func(root, lit ast.Node, hole func(*ast.Ident) ast.Node) {
		triple := false
		switch t := lit.(type) {
		case *ast.StringLit:
			triple = t.Triple
		case *ast.StringInterp:
			triple = t.Triple
		}
		key, ok := k.node(lit)
		if !triple || !ok || done[field{lit, "around"}] {
			return
		}
		done[field{lit, "around"}] = true
		const mark = "\x00left out\x00"
		before, after, _ := strings.Cut(format.RenderNode(hole(&ast.Ident{Name: mark})), mark)
		r := k.row(f, "texts")
		r.Reset()
		r.put0("at", key)
		r.put("before", before)
		r.put("after", after)
		r.WriteByte('}')
		out = append(out, r.String())
	}
	arounds := func(root ast.Node) {
		switch r := root.(type) {
		case *ast.Binary:
			around(r, r.Left, func(hole *ast.Ident) ast.Node { c := *r; c.Left = hole; return &c })
			around(r, r.Right, func(hole *ast.Ident) ast.Node { c := *r; c.Right = hole; return &c })
		case *ast.Call:
			for i, a := range r.Args {
				named, _ := a.(*ast.NamedArg)
				lit := a
				if named != nil {
					lit = named.Value
				}
				around(r, lit, func(hole *ast.Ident) ast.Node {
					c := *r
					c.Args = append([]ast.Node(nil), r.Args...)
					c.Args[i] = hole
					if named != nil {
						arg := *named
						arg.Value = hole
						c.Args[i] = &arg
					}
					return &c
				})
			}
		}
	}
	// What a test's blocks end in is shown when it is a failure.
	ends := func(body ast.Node) {
		if ast.IsNilNode(body) {
			return
		}
		ast.Inspect(body, func(n ast.Node) bool {
			switch n := n.(type) {
			case *ast.Block:
				if len(n.Stmts) > 0 {
					if last, ok := n.Stmts[len(n.Stmts)-1].(*ast.ExprStmt); ok {
						write(last.Expr)
					}
				}
			case *ast.Return:
				write(n.Value)
			}
			return true
		})
	}
	// An assertion shows the values of its subject's operands.
	var shown func(n ast.Node)
	shown = func(n ast.Node) {
		write(n)
		if b, ok := n.(*ast.Binary); ok {
			shown(b.Left)
			shown(b.Right)
			return
		}
		for _, o := range ast.EvaluatedOperands(n) {
			shown(o)
		}
	}
	asserted := func(root ast.Node) {
		shown(root)
		arounds(root)
		// A comparison in one of its arms shows its own.
		ast.Inspect(root, func(n ast.Node) bool {
			if b, ok := n.(*ast.Binary); ok && slices.Contains([]string{"==", "!=", "<", ">", "<=", ">="}, b.Op) {
				write(b.Left)
				write(b.Right)
			}
			_, lambda := n.(*ast.Lambda)
			return !lambda
		})
	}
	visit := func(n ast.Node) bool {
		switch n := n.(type) {
		case *ast.FuncDef:
			if n.Expansion != nil {
				out = append(out, k.made(f, n, n.Expansion.Keyword, n.Body.Stmts[0].(*ast.ExprStmt).Expr.(*ast.Call), n))
			}
		case *ast.ExternFunc:
			if why, ok := f.fa.HostJSONForms[n]; ok {
				put(n, "host", func() string { return why })
			}
		case *ast.OnceBinding:
			if n.Expansion != nil {
				out = append(out, k.made(f, n, n.Expansion.Keyword, n.Value.(*ast.Call), nil))
			}
		case *ast.Dbg:
			write(n.Expr)
		case *ast.TryOp:
			write(n)
		case *ast.Unwrap:
			put(n, "must", func() string { return analysis.UnwrapSource(n.Expr) })
		case *ast.TaggedString:
			write(n)
		case *ast.Binding:
			if !analysis.IsSynthesizedLine(n.Line) {
				write(n.Value)
			}
		case *ast.PatternDestructure:
			write(n)
		case *ast.Subtests:
			write(n.Rows)
			write(n.Name)
		case *ast.TestDecl:
			write(n.Boot)
			write(n.Setup)
			ends(n.Setup)
			ends(n.Body)
		case *ast.Assertion:
			asserted(n.Expr)
		case *ast.Call:
			// `testing.check`, by any name.
			if c := f.fa.CalleeOf(n.Func); c.Kind == analysis.CalleeKeyword && len(n.Args) == 1 {
				ref := c.Ref
				for ref.Resolved != nil && ref.Resolved != ref {
					ref = ref.Resolved
				}
				if ref.Kind == analysis.SymbolAssertion {
					asserted(n.Args[0])
				}
			}
		case *ast.Binary:
			if n.Op == "|>" {
				write(n.Left)
				right := n.Right
				for {
					grouped, ok := right.(*ast.GroupedExpr)
					if !ok {
						break
					}
					right = grouped.Expr
				}
				write(right)
				switch right := right.(type) {
				case *ast.TryOp:
					write(n)
				case *ast.Unwrap:
					put(right, "must", func() string {
						plain := *n
						plain.Right = right.Expr
						return analysis.UnwrapSource(&plain)
					})
				}
			}
		}
		return true
	}
	for _, n := range f.nodes {
		ast.Inspect(n, visit)
		for _, t := range ast.AttachedTestsOf(n) {
			ends(t.Body)
		}
		if block, ok := n.(*ast.ImplBlock); ok {
			for _, item := range block.Items {
				for _, t := range ast.AttachedTestsOf(item) {
					ends(t.Body)
				}
			}
		}
	}
	for _, n := range f.extras {
		ast.Inspect(n, visit)
	}
	return out
}

// made is the row of what decl, a declaration keyword expanded into, holds:
// the name and the table of a phrase, with the function of std/phrase that
// takes each of its parameters, or of a noun, and the files of an embed with
// the directories it names that do not exist. call is the call it was
// expanded into, and fn the function of a phrase.
func (k *exKeys) made(f *exFile, decl ast.Node, keyword string, call *ast.Call, fn *ast.FuncDef) string {
	key, _ := k.node(decl)
	r := k.row(f, "texts")
	r.Reset()
	r.put0("at", key)
	r.put("made", keyword)
	texts := func(name string, items []ast.Node, text func(ast.Node) string) {
		r.name(name)
		r.WriteByte('[')
		for i, item := range items {
			if i > 0 {
				r.WriteByte(',')
			}
			r.text(text(item))
		}
		r.WriteByte(']')
	}
	literal := func(n ast.Node) string { return n.(*ast.StringLit).Value }
	if files, ok := call.Args[0].(*ast.EmbeddedFiles); ok {
		r.name("files")
		r.value(reflect.ValueOf(files.Files))
		texts("missing", call.Args[1].(*ast.ListLit).Items, literal)
	} else {
		table := call.Args[1].(*ast.StringLit)
		r.put("name", literal(call.Args[0]))
		if fn == nil {
			r.put("table", table.Value)
		} else {
			typed, _ := analysis.PhraseTableText(f.fa, fn, table)
			r.put("table", typed)
			texts("arguments", call.Args[2].(*ast.ListLit).Items, func(n ast.Node) string {
				return n.(*ast.Call).Func.(*ast.FieldAccess).Field.Name
			})
		}
	}
	r.WriteByte('}')
	return r.String()
}

// cases is a row for each body a test of f runs, by the body's key: the name a
// report gives it and the clock and the boot of its group, once for each row
// of the group's table.
func (k *exKeys) cases(f *exFile) []string {
	groups := map[ast.Node]*ast.TestDecl{}
	for _, n := range f.nodes {
		ast.Inspect(n, func(n ast.Node) bool {
			if t, ok := n.(*ast.TestDecl); ok && !ast.IsNilNode(t.Boot) {
				groups[t.Boot] = t
			}
			return true
		})
	}
	rows := map[string]*exRow{}
	var keys []string
	for _, c := range frontend.CollectTestCases(f.nodes) {
		key, ok := k.node(c.Body)
		if !ok {
			continue
		}
		r := rows[key]
		if r == nil {
			r = k.row(f, "texts")
			r.Reset()
			r.put0("at", key)
			r.name("cases")
			r.WriteByte('[')
			rows[key] = r
			keys = append(keys, key)
		} else {
			r.WriteByte(',')
		}
		r.WriteByte('{')
		r.put("name", c.FullName())
		if c.Clock == "Virtual" {
			r.put("clock", c.Clock)
		}
		for _, frame := range c.Setup {
			group := groups[frame.Boot]
			boot := analysis.TestGroupBoot(f.fa, group)
			if at, ok := k.node(boot); ok && boot != nil {
				r.put("boot", at)
				r.put("boot_text", "boot "+format.RenderNode(frame.Boot))
				r.name("boot_line")
				r.WriteString(strconv.Itoa(group.BootLine))
			}
		}
		r.WriteByte('}')
	}
	var out []string
	for _, key := range keys {
		out = append(out, rows[key].String()+"]}")
	}
	return out
}

// exNoTree are the fields the tree leaves out: comments and doc text, and
// what a declaration's keyword or derive kept for the checker alone.
var exNoTree = map[string]bool{
	"ast.TriviaCarrier": true, "ast.SpanCarrier": true, "ast.ItemComments": true, "*ast.ItemComments": true,
	"[]ast.Trivia": true, "ast.implPending": true,
}

// treeNode writes n and the nodes under it. A node another part of the tree
// holds is written as its key alone.
func (r *exRow) treeNode(n ast.Node) {
	key, ok := r.k.node(n)
	if !ok {
		r.k.add(r.f, n, r.k.unique(r.base))
		key, _ = r.k.node(n)
	}
	r.put0("node", n.NodeType())
	r.put("at", key)
	if span, ok := writtenSpan(r.f, n); ok && !strings.HasPrefix(key, r.f.name+":"+span+":") {
		r.put("text", span)
	}
	r.k.schema.noteNode(reflect.TypeOf(n).Elem())
	v := reflect.ValueOf(n).Elem()
	// placed says the key gives n's Line and Col, or no text holds them.
	placed := analysis.IsSynthesizedLine(n.LineNum())
	if h, ok := n.(ast.HasSpan); ok && !placed {
		l, c := v.FieldByName("Line"), v.FieldByName("Col")
		placed = l.IsValid() && c.IsValid() && int(l.Int()) == h.GetSpan().StartLine && int(c.Int()) == h.GetSpan().StartCol
	}
	held := map[ast.Node]bool{}
	ast.Children(n, func(c ast.Node) { held[c] = true })
	for _, h := range hiddenNodes(n) {
		held[h.node] = true
	}
	r.treeFields(v, key, held, placed)
	r.WriteByte('}')
}

func (r *exRow) put0(name, value string) {
	r.WriteByte('{')
	r.put(name, value)
}

func (r *exRow) treeFields(v reflect.Value, key string, held map[ast.Node]bool, placed bool) {
	t := v.Type()
	for i := 0; i < t.NumField(); i++ {
		f := readable(v.Field(i))
		name := t.Field(i).Name
		if c, ok := f.Interface().(ast.SpanCarrier); ok && !reflect.PointerTo(t).Implements(exNodeOf) && c.Span != (ast.Span{}) {
			r.name("Span")
			r.value(reflect.ValueOf(c.Span))
			continue
		}
		if f.IsZero() || exNoTree[t.Field(i).Type.String()] || name == "Doc" || placed && (name == "Line" || name == "Col") {
			continue
		}
		if e, ok := f.Interface().(*ast.Expansion); ok {
			// What the keyword keeps of its declaration is the checker's.
			r.put(name, e.Keyword)
			continue
		}
		r.name(name)
		r.base = key + "." + name
		r.treeValue(f, key, held)
	}
}

func (r *exRow) treeValue(v reflect.Value, key string, held map[ast.Node]bool) {
	if v.Type().Implements(exNodeOf) {
		if v.IsNil() {
			r.WriteString("null")
			return
		}
		n := v.Interface().(ast.Node)
		if _, known := r.k.node(n); known && !held[n] {
			k, _ := r.k.node(n)
			r.text(k)
			return
		}
		r.treeNode(n)
		return
	}
	switch v.Kind() {
	case reflect.Slice:
		r.WriteByte('[')
		for i := 0; i < v.Len(); i++ {
			if i > 0 {
				r.WriteByte(',')
			}
			r.treeValue(v.Index(i), key, held)
		}
		r.WriteByte(']')
	case reflect.Struct:
		if v.Type() == exSpanOf {
			r.value(v)
			return
		}
		// A struct held by value: a node (a parameter's branch, a
		// decorator) or a plain part of one.
		if v.CanAddr() && v.Addr().Type().Implements(exNodeOf) {
			r.treeNode(v.Addr().Interface().(ast.Node))
			return
		}
		r.k.schema.noteNode(v.Type())
		r.WriteByte('{')
		r.treeFields(readable(v), key, held, false)
		r.WriteByte('}')
	case reflect.Interface, reflect.Pointer:
		if v.IsNil() {
			r.WriteString("null")
			return
		}
		if e := v.Elem(); e.Kind() == reflect.Pointer && e.Elem().Kind() == reflect.Struct {
			r.treeValue(e, key, held)
		} else if e.Kind() == reflect.Struct {
			// A part of a string says which part it is.
			r.k.schema.noteNode(e.Type())
			r.put0("part", e.Type().Name())
			r.treeFields(readable(e), key, held, false)
			r.WriteByte('}')
		} else {
			r.treeValue(e, key, held)
		}
	default:
		r.value(v)
	}
}

// --- the Go source's names --------------------------------------------------------

// exSchema reads from the compiler's source what its values do not say: a
// constant's name, and a field's doc comment for the README. Every writer
// of one program shares it, so mark takes its lock.
type exSchema struct {
	constants map[string]map[int64]string
	structs   map[string]*goStruct
	mu        chan struct{}
	noted     map[string]bool
	tabled    map[string]bool
	nodeTypes map[string]bool
}

// goStruct is a struct as its Go source declares it.
type goStruct struct {
	doc    string
	fields []goField
}

type goField struct{ name, typ, doc string }

func newExSchema(root string, packages ...string) (*exSchema, error) {
	s := &exSchema{constants: map[string]map[int64]string{}, structs: map[string]*goStruct{}, mu: make(chan struct{}, 1),
		noted: map[string]bool{}, tabled: map[string]bool{}, nodeTypes: map[string]bool{}}
	for _, pkg := range packages {
		if err := s.read(filepath.Join(root, filepath.FromSlash(pkg))); err != nil {
			return nil, err
		}
	}
	return s, nil
}

// noImports checks a package's constants without its imports, which none of
// them is made from.
type noImports struct{}

func (noImports) Import(path string) (*gotypes.Package, error) {
	return nil, fmt.Errorf("not imported: %s", path)
}

func (s *exSchema) read(dir string) error {
	pkg, err := build.ImportDir(dir, 0)
	if err != nil {
		return err
	}
	fset := gotoken.NewFileSet()
	var files []*goast.File
	for _, name := range pkg.GoFiles {
		file, err := goparser.ParseFile(fset, filepath.Join(dir, name), nil, goparser.ParseComments)
		if err != nil {
			return err
		}
		files = append(files, file)
		goast.Inspect(file, func(n goast.Node) bool {
			d, ok := n.(*goast.GenDecl)
			if !ok {
				return true
			}
			for _, spec := range d.Specs {
				ts, ok := spec.(*goast.TypeSpec)
				if !ok {
					continue
				}
				if st, ok := ts.Type.(*goast.StructType); ok {
					s.structs[pkg.Name+"."+ts.Name.Name] = goStructOf(d, ts, st)
				}
			}
			return false
		})
	}
	info := &gotypes.Info{Defs: map[*goast.Ident]gotypes.Object{}}
	conf := gotypes.Config{Importer: noImports{}, IgnoreFuncBodies: true, Error: func(error) {}}
	_, _ = conf.Check(pkg.Name, fset, files, info)
	var consts []*gotypes.Const
	for _, obj := range info.Defs {
		if c, ok := obj.(*gotypes.Const); ok && c.Name() != "_" {
			consts = append(consts, c)
		}
	}
	slices.SortFunc(consts, func(a, b *gotypes.Const) int { return int(a.Pos() - b.Pos()) })
	for _, c := range consts {
		named, ok := c.Type().(*gotypes.Named)
		if !ok || c.Val().Kind() != constant.Int {
			continue
		}
		value, _ := constant.Int64Val(c.Val())
		of := pkg.Name + "." + named.Obj().Name()
		if s.constants[of] == nil {
			s.constants[of] = map[int64]string{}
		}
		if _, first := s.constants[of][value]; !first {
			s.constants[of][value] = c.Name()
		}
	}
	return nil
}

func goStructOf(d *goast.GenDecl, ts *goast.TypeSpec, st *goast.StructType) *goStruct {
	doc := ts.Doc
	if doc == nil {
		doc = d.Doc
	}
	out := &goStruct{doc: oneLine(doc.Text())}
	last := ""
	for _, f := range st.Fields.List {
		text := oneLine(f.Doc.Text() + " " + f.Comment.Text())
		if text == "" {
			text = last
		}
		last = text
		for _, n := range f.Names {
			out.fields = append(out.fields, goField{n.Name, gotypes.ExprString(f.Type), text})
		}
	}
	return out
}

func oneLine(s string) string { return strings.Join(strings.Fields(s), " ") }

// constant is the name of the Go constant v is, for a type with constants.
func (s *exSchema) constant(v reflect.Value) (string, bool) {
	names := s.constants[v.Type().String()]
	if names == nil {
		return "", false
	}
	n := int64(0)
	if v.CanInt() {
		n = v.Int()
	} else {
		n = int64(v.Uint())
	}
	name, ok := names[n]
	return name, ok
}

func (s *exSchema) mark(in map[string]bool, name string) {
	s.mu <- struct{}{}
	in[name] = true
	<-s.mu
}

func (s *exSchema) note(t reflect.Type) { s.mark(s.noted, t.String()) }

func (s *exSchema) noteNode(t reflect.Type) { s.mark(s.nodeTypes, t.String()) }

func (s *exSchema) noteField(of reflect.Type, name string) {
	s.mark(s.tabled, of.String()+"."+name)
}

// describe writes the README's list of names, each a struct of the
// compiler's, with its fields, and adds to enums the types of theirs whose
// values are written as constants' names.
func (s *exSchema) describe(b *strings.Builder, names []string, enums map[string]bool, field func(string) bool) {
	for _, name := range names {
		st := s.structs[name]
		if st == nil {
			continue
		}
		fmt.Fprintf(b, "\n#### `%s`\n\n%s\n\n", name[strings.Index(name, ".")+1:], st.doc)
		for _, f := range st.fields {
			if field == nil || field(f.name) {
				typ := strings.TrimLeft(f.typ, "[]*")
				if !strings.Contains(typ, ".") {
					typ = name[:strings.Index(name, ".")+1] + typ
				}
				if s.constants[typ] != nil {
					enums[typ] = true
				}
				fmt.Fprintf(b, "- `%s` (`%s`): %s\n", f.name, f.typ, f.doc)
			}
		}
	}
}
