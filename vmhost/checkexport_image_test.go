package vmhost

// What TestCheckExport writes of a lowering: each function in a text whose
// temporaries, blocks, locals and deferred calls are numbered in the order one
// walk meets them, so two builders that make the same code number it alike.
// The instructions are written by reflection over their Go structs, so a new
// one is exported with no change here. The export's README describes the
// result (checkexport_readme_test.go).

import (
	"fmt"
	"math"
	"reflect"
	"slices"
	"sort"
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/irbuild"
)

// exImage writes the modules of one lowering.
type exImage struct {
	strings.Builder
	k *exKeys
	// layouts is each layout a type of the image has, by the type.
	layouts map[string]string
	seen    map[*ir.ValType]bool
	// named is what the text calls each function that has no linkage name.
	named map[*ir.Func]string
	funcs int
}

// exFunc is the numbering of the function being written.
type exFunc struct {
	x      *exImage
	name   string
	file   string
	temps  map[ir.Temp]int
	order  []ir.Temp
	blocks map[ir.BlockID]int
	defers map[int]int
	// locals are the symbols the function and those around it bind.
	locals map[*ir.Symbol]string
	counts map[string]int
	nested []*ir.Func
}

var (
	exIRTemp   = reflect.TypeOf(ir.Temp(0))
	exIRBlock  = reflect.TypeOf(ir.BlockID(0))
	exIRSymbol = reflect.TypeOf((*ir.Symbol)(nil))
	exIRFunc   = reflect.TypeOf((*ir.Func)(nil))
	exIRCell   = reflect.TypeOf((*ir.Cell)(nil))
	exIRType   = reflect.TypeOf((*ir.Type)(nil))
	exIRVal    = reflect.TypeOf((*ir.ValType)(nil))
	exIRModule = reflect.TypeOf((*ir.Module)(nil))
	exIRPos    = reflect.TypeOf(ir.Pos{})
)

// hidden is the field of v named name, which another package hides.
func hidden(v reflect.Value, name string) reflect.Value {
	return readable(v.FieldByName(name))
}

// symName is a symbol's linkage name, or for one with none its own name.
func (x *exImage) symName(s *ir.Symbol) string {
	switch {
	case s == nil:
		return "_"
	case s.Link() != "":
		return "@" + strconv.Quote(x.k.clean(s.Link()))
	}
	return strconv.Quote(x.k.clean(s.Name()))
}

func (x *exImage) funcName(f *ir.Func) string {
	if f == nil {
		return "_"
	}
	if name, ok := x.named[f]; ok {
		return name
	}
	if f.Sym() != nil {
		return x.symName(f.Sym())
	}
	return strconv.Quote(x.k.clean(f.Name()))
}

// valType is t's spelling, noting the layout it and the types in it have.
func (x *exImage) valType(t *ir.ValType) string {
	if t == nil {
		return "_"
	}
	x.layout(t)
	return x.k.clean(t.String())
}

func (x *exImage) layout(t *ir.ValType) {
	if t == nil || x.seen[t] {
		return
	}
	x.seen[t] = true
	v := reflect.ValueOf(t).Elem()
	for _, e := range hidden(v, "elems").Interface().([]*ir.ValType) {
		x.layout(e)
	}
	x.layout(hidden(v, "result").Interface().(*ir.ValType))
	l := hidden(v, "layout").Interface().(*ir.Layout)
	if l == nil {
		return
	}
	var b strings.Builder
	fields := func(fs []ir.Field) {
		for _, f := range fs {
			fmt.Fprintf(&b, " %s: %s;", f.Name, x.valType(f.Type))
		}
	}
	b.WriteString(" {")
	fields(l.Fields)
	for _, vr := range l.Variants {
		form, _ := x.k.schema.constant(reflect.ValueOf(vr.Form))
		fmt.Fprintf(&b, " variant %s %s", vr.Name, form)
		if vr.Spread {
			b.WriteString(" spread")
		}
		b.WriteString(" (")
		fields(vr.Fields)
		b.WriteString(" )")
	}
	b.WriteString(" }")
	x.layouts[x.k.clean(t.String())+b.String()] = ""
}

// pos writes a position, with its file when it is not the one in hand.
func (x *exImage) pos(p ir.Pos, in string) string {
	if !p.IsValid() {
		return "@_"
	}
	s := fmt.Sprintf("@%d:%d-%d:%d", p.Line(), p.Col(), p.EndLine(), p.EndCol())
	if p.Synthesized() {
		s += "~"
	}
	if file := x.k.position(nil, p.File(), 0, 0, "image file"); file != in {
		s += "(" + file + ")"
	}
	return s
}

func (f *exFunc) temp(t ir.Temp) string {
	if t == ir.NoTemp {
		return "_"
	}
	n, ok := f.temps[t]
	if !ok {
		n = len(f.temps) + 1
		f.temps[t] = n
		f.order = append(f.order, t)
	}
	return "t" + strconv.Itoa(n)
}

// bind numbers a symbol the function binds.
func (f *exFunc) bind(s *ir.Symbol) {
	if s == nil || s.Link() != "" || f.locals[s] != "" {
		return
	}
	f.counts[s.Name()]++
	f.locals[s] = "%" + strconv.Quote(s.Name()) + "." + strconv.Itoa(f.counts[s.Name()])
}

func (f *exFunc) sym(s *ir.Symbol) string {
	if name, ok := f.locals[s]; ok {
		return name
	}
	return f.x.symName(s)
}

// value writes one operand or property of an instruction.
func (f *exFunc) value(v reflect.Value) string {
	switch v.Type() {
	case exIRTemp:
		return f.temp(v.Interface().(ir.Temp))
	case exIRBlock:
		return "b" + strconv.Itoa(f.blocks[v.Interface().(ir.BlockID)])
	case exIRSymbol:
		return f.sym(v.Interface().(*ir.Symbol))
	case exIRPos:
		return f.x.pos(v.Interface().(ir.Pos), f.file)
	case exIRVal:
		return f.x.valType(v.Interface().(*ir.ValType))
	case exIRType:
		t := v.Interface().(*ir.Type)
		if t == nil {
			return "_"
		}
		form, _ := f.x.k.schema.constant(hidden(reflect.ValueOf(t).Elem(), "form"))
		return "{" + strconv.Quote(f.x.k.clean(t.Name())) + " " + form + " " +
			f.x.valType(hidden(reflect.ValueOf(t).Elem(), "val").Interface().(*ir.ValType)) + "}"
	case exIRModule:
		return strconv.Quote(f.x.moduleName(v.Interface().(*ir.Module)))
	case exIRCell:
		return f.x.symName(v.Interface().(*ir.Cell).Sym())
	case exIRFunc:
		fn := v.Interface().(*ir.Func)
		if fn != nil && fn.Sym() == nil {
			if _, known := f.x.named[fn]; !known {
				f.nested = append(f.nested, fn)
				f.x.named[fn] = f.name + "/" + strconv.Itoa(len(f.nested))
			}
		}
		return f.x.funcName(fn)
	}
	switch v.Kind() {
	case reflect.Bool:
		return strconv.FormatBool(v.Bool())
	case reflect.String:
		return strconv.Quote(f.x.k.clean(v.String()))
	case reflect.Float64:
		return strconv.FormatFloat(v.Float(), 'g', -1, 64)
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64,
		reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64:
		if name, ok := f.x.k.schema.constant(v); ok {
			return name
		}
		return fmt.Sprint(v.Interface())
	case reflect.Array, reflect.Slice:
		parts := make([]string, v.Len())
		for i := range parts {
			parts[i] = f.value(readable(v.Index(i)))
		}
		return "[" + strings.Join(parts, " ") + "]"
	case reflect.Interface, reflect.Pointer:
		if v.IsNil() {
			return "_"
		}
		if s, ok := v.Interface().(fmt.Stringer); ok && v.Elem().Type().PkgPath() == "math/big" {
			return s.String()
		}
		if in, ok := v.Interface().(ir.Instr); ok {
			return f.instr(in)
		}
		if v.Elem().Kind() == reflect.Struct {
			return "{" + strings.TrimSpace(f.fields(v.Elem())) + "}"
		}
		return f.value(v.Elem())
	case reflect.Struct:
		return "{" + strings.TrimSpace(f.fields(v)) + "}"
	}
	panic(fmt.Sprintf("checkexport: an image holds a %s", v.Type()))
}

// fields is each field of v that is not zero, ` name=value`, its own
// position last.
func (f *exFunc) fields(v reflect.Value) string {
	v = readable(v)
	f.x.k.schema.note(v.Type())
	var b strings.Builder
	pos := ""
	for i := 0; i < v.NumField(); i++ {
		sf := v.Type().Field(i)
		fv := readable(v.Field(i))
		_, named := f.x.k.schema.constants[sf.Type.String()]
		switch {
		case sf.Name == "pos":
			pos = " " + f.value(fv)
			continue
		case fv.Kind() == reflect.Float64 && math.Float64bits(fv.Float()) != 0 || named:
		case fv.IsZero():
			continue
		}
		if sf.Name == "id" && fv.Kind() == reflect.Int {
			// A deferred call's number.
			id := int(fv.Int())
			if f.defers[id] == 0 {
				f.defers[id] = len(f.defers) + 1
			}
			fmt.Fprintf(&b, " id=%d", f.defers[id])
			continue
		}
		b.WriteString(" " + sf.Name + "=" + f.value(fv))
	}
	return b.String() + pos
}

func (f *exFunc) instr(in any) string {
	v := reflect.ValueOf(in).Elem()
	return v.Type().Name() + f.fields(v)
}

// function writes fn, and after it the functions it makes values of.
func (x *exImage) function(fn *ir.Func, around *exFunc) {
	x.funcs++
	f := &exFunc{x: x, name: x.funcName(fn), temps: map[ir.Temp]int{}, blocks: map[ir.BlockID]int{},
		defers: map[int]int{}, locals: map[*ir.Symbol]string{}, counts: map[string]int{}}
	region := reflect.ValueOf(fn.Region).Elem()
	at := hidden(region, "pos").Interface().(ir.Pos)
	if at.IsValid() {
		f.file = x.k.position(nil, at.File(), 0, 0, "image file")
	}
	if around != nil {
		for s, name := range around.locals {
			f.locals[s] = "^" + name
		}
	}
	order := exBlockOrder(fn.Blocks())
	for i, b := range order {
		f.blocks[b.ID()] = i
	}
	var params []string
	for _, p := range fn.Params() {
		f.bind(p.Sym)
		params = append(params, f.sym(p.Sym)+" "+f.temp(p.Temp))
	}
	for _, b := range order {
		for _, in := range b.Instrs() {
			if bind, ok := in.(*ir.Bind); ok {
				f.bind(hidden(reflect.ValueOf(bind).Elem(), "sym").Interface().(*ir.Symbol))
			}
		}
	}
	fmt.Fprintf(x, "func %s %s (%s) in %s%s\n", f.name, strconv.Quote(x.k.clean(fn.Name())), strings.Join(params, ", "), f.file, " "+x.pos(at, f.file))
	if impl, ok := fn.Sym().Impl(); ok {
		fmt.Fprintf(x, "  impl type=%q interface=%q func=%q\n", impl.Type, impl.Interface, impl.Func)
	}
	for i, b := range order {
		fmt.Fprintf(x, "  b%d %q", i, b.Label())
		if to, ok := b.Fault(); ok {
			fmt.Fprintf(x, " fault=b%d %s", f.blocks[to], x.pos(hidden(reflect.ValueOf(b).Elem(), "faultPos").Interface().(ir.Pos), f.file))
		}
		x.WriteString(" " + x.pos(hidden(reflect.ValueOf(b).Elem(), "pos").Interface().(ir.Pos), f.file) + "\n")
		marks := b.Stmts()
		mark := func(at int) {
			for _, m := range marks {
				if m.Index == at {
					kind, _ := x.k.schema.constant(reflect.ValueOf(m.Kind))
					fmt.Fprintf(x, "    mark %s %s\n", kind, x.pos(m.Pos, f.file))
				}
			}
		}
		for j, in := range b.Instrs() {
			mark(j)
			x.WriteString("    " + f.instr(in) + "\n")
		}
		mark(len(b.Instrs()))
		if b.Term() != nil {
			x.WriteString("    " + f.instr(b.Term()) + "\n")
		}
	}
	for _, v := range fn.Vars() {
		x.WriteString("  var" + f.fields(reflect.ValueOf(v)) + "\n")
	}
	for _, p := range fn.Pipes() {
		x.WriteString("  pipe" + f.fields(reflect.ValueOf(p)) + "\n")
	}
	for i := 0; i < len(f.order); i++ {
		fmt.Fprintf(x, "  type t%d %s\n", i+1, x.valType(fn.TempType(f.order[i])))
	}
	for i := 0; i < len(f.nested); i++ {
		x.function(f.nested[i], f)
	}
}

// exBlockOrder is blocks from the first, each followed by the blocks its
// terminator goes to, in the terminator's order, and then by its fault
// block, all the way down; blocks nothing goes to come last as they are.
func exBlockOrder(blocks []*ir.Block) []*ir.Block {
	byID := map[ir.BlockID]*ir.Block{}
	for _, b := range blocks {
		byID[b.ID()] = b
	}
	done := map[*ir.Block]bool{}
	var out []*ir.Block
	var visit func(b *ir.Block)
	visit = func(b *ir.Block) {
		if b == nil || done[b] {
			return
		}
		done[b] = true
		out = append(out, b)
		if t := b.Term(); t != nil {
			for _, id := range t.AppendSuccessors(nil) {
				visit(byID[id])
			}
		}
		if to, ok := b.Fault(); ok {
			visit(byID[to])
		}
	}
	for _, b := range blocks {
		visit(b)
	}
	return out
}

// moduleName is m's name, a source file's as the export spells the file.
func (x *exImage) moduleName(m *ir.Module) string {
	if f := x.k.file(m.Name()); f != nil {
		return f.name
	}
	return x.k.clean(m.Name())
}

// module writes m: what it declares and dispatches, then its functions, both
// in the order of their text.
func (x *exImage) module(m *ir.Module) {
	fmt.Fprintf(x, "module %q\n", x.moduleName(m))
	none := &exFunc{x: x, name: "module", temps: map[ir.Temp]int{}, blocks: map[ir.BlockID]int{}, defers: map[int]int{}, locals: map[*ir.Symbol]string{}}
	var rows []string
	row := func(format string, args ...any) { rows = append(rows, fmt.Sprintf(format, args...)) }
	funcs := slices.Clone(m.Funcs())
	extra := func(f *ir.Func) string {
		if f != nil && !slices.Contains(funcs, f) {
			funcs = append(funcs, f)
		}
		return x.funcName(f)
	}
	if m.Boot() != nil {
		row("boot %s", x.symName(m.Boot()))
	}
	if m.MainFailure() != nil {
		row("main_failure %s", x.symName(m.MainFailure()))
	}
	if m.MainExits() {
		row("main_exits")
	}
	if b := m.BootDeclared(); b != (ir.BootDecl{}) {
		row("boot_declared%s", none.fields(reflect.ValueOf(b)))
	}
	for _, s := range m.TestBoots() {
		row("test_boot %s", x.symName(s))
	}
	for _, c := range m.Cells() {
		row("cell %s type=%s initializer=%s", x.symName(c.Sym()), none.value(reflect.ValueOf(c.Type())), extra(c.Initializer()))
	}
	for i, t := range m.Tests() {
		f := t.Fn()
		if f != nil && f.Sym() == nil {
			x.named[f] = fmt.Sprintf("test/%d", i+1)
		}
		row("test %04d %q func=%s group=%s", i+1, t.Name(), extra(f), none.value(reflect.ValueOf(t.Group())))
	}
	for _, im := range m.Impls() {
		row("dispatch method=%s type=%s func=%s", x.symName(im.Method), x.symName(im.Type), x.symName(im.Func))
	}
	for _, d := range []struct {
		name string
		rows []ir.DisplayImpl
	}{{"display", m.DisplayImpls()}, {"row_debug", m.RowDebugImpls()}, {"equates", m.EquatableImpls()}, {"hashes", m.HashableImpls()}} {
		for _, i := range d.rows {
			row("%s type=%s func=%s", d.name, x.symName(i.Type), x.symName(i.Func))
		}
	}
	for _, s := range m.UnretainedImpls() {
		row("unretained %s", x.symName(s))
	}
	sort.Strings(rows)
	for _, r := range rows {
		x.WriteString("  " + r + "\n")
	}
	sort.SliceStable(funcs, func(i, j int) bool { return x.funcName(funcs[i]) < x.funcName(funcs[j]) })
	for _, f := range funcs {
		x.function(f, nil)
	}
}

// imageText is res's modules that own answers, and what a load checks of the
// program's literals and subtypes, with how many functions it holds.
func imageText(k *exKeys, res *irbuild.Result, own func(*ir.Module) bool) (string, int) {
	x := &exImage{k: k, layouts: map[string]string{}, seen: map[*ir.ValType]bool{}, named: map[*ir.Func]string{}}
	mods := slices.DeleteFunc(res.IRModules(), func(m *ir.Module) bool { return !own(m) })
	sort.SliceStable(mods, func(i, j int) bool { return mods[i].Name() < mods[j].Name() })
	for _, m := range mods {
		x.module(m)
	}
	held := &exFunc{x: x, name: "site", temps: map[ir.Temp]int{}, blocks: map[ir.BlockID]int{}, defers: map[int]int{}, locals: map[*ir.Symbol]string{}}
	for _, s := range []struct {
		name  string
		sites any
	}{{"literal", res.Literals}, {"subtype", res.Subtypes}, {"subtype_rule", res.SubtypeRules}, {"export", res.Exports}, {"host_fn", res.HostFns}} {
		v := reflect.ValueOf(s.sites)
		for i := 0; i < v.Len(); i++ {
			fmt.Fprintf(x, "%s%s\n", s.name, held.siteFields(v.Index(i)))
		}
	}
	for _, key := range res.HostKeys() {
		fmt.Fprintf(x, "host_key %q\n", key)
	}
	for i := 0; i < len(held.nested); i++ {
		x.function(held.nested[i], nil)
	}
	for _, l := range sortedKeys(x.layouts) {
		x.WriteString("layout " + l + "\n")
	}
	return x.String(), x.funcs
}

// siteFields is fields for a record irbuild keeps beside the image, whose
// checker types and nodes are written as the checker's records write them.
func (f *exFunc) siteFields(v reflect.Value) string {
	v = readable(v)
	f.x.k.schema.note(v.Type())
	var b strings.Builder
	for i := 0; i < v.NumField(); i++ {
		if fv := readable(v.Field(i)); !fv.IsZero() {
			b.WriteString(" " + v.Type().Field(i).Name + "=" + f.siteValue(fv))
		}
	}
	return b.String()
}

func (f *exFunc) siteValue(v reflect.Value) string {
	t := v.Type()
	switch {
	case t.Implements(exTypeOf) || t.Implements(exNodeOf):
		r := &exRow{k: f.x.k, what: "site"}
		r.value(v)
		return r.String()
	case strings.HasPrefix(strings.TrimPrefix(t.String(), "*"), "ir."):
		return f.value(v)
	case v.Kind() == reflect.Slice:
		parts := make([]string, v.Len())
		for i := range parts {
			parts[i] = f.siteValue(readable(v.Index(i)))
		}
		return "[" + strings.Join(parts, " ") + "]"
	case v.Kind() == reflect.Interface && !v.IsNil():
		return f.siteValue(readable(v.Elem()))
	case v.Kind() == reflect.Pointer && !v.IsNil():
		return f.siteValue(v.Elem())
	case v.Kind() == reflect.Struct:
		return "{" + strings.TrimSpace(f.siteFields(v)) + "}"
	}
	return f.value(v)
}
