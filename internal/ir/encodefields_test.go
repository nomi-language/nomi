package ir_test

import (
	"reflect"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ir"
)

// encodedFields is every field of every type encode.go writes, as encode.go
// writes it. A round trip cannot notice a field the encoder never learned
// about: the decoder leaves it zero and re-encoding skips it again, so the
// bytes still agree. This pin is what notices: add a field to any of these
// types and this test fails until encode.go and decode.go carry it, and
// FormatVersion moves.
//
// Two fields are deliberately not encoded. Module.lint is LintModuleAdded's
// progress, and a decoded module starts it over. Module.abstract marks a
// module of abstract bodies, which the encoder refuses to write
// (Module.SetAbstract), so every module it writes is a plain one.
var encodedFields = map[reflect.Type]string{
	reflect.TypeFor[ir.Image]():         "Modules Entry HostKeys HasMain Root Exports HostFns Locales Files",
	reflect.TypeFor[ir.Export]():        "Name Func Params Result Encode",
	reflect.TypeFor[ir.ExportParam]():   "Name Type Decode",
	reflect.TypeFor[ir.HostFn]():        "Key Name Params Result Decode NoJSON",
	reflect.TypeFor[ir.HostFnParam]():   "Name Type Encode",
	reflect.TypeFor[ir.Pos]():           "file line col endLine endCol synth stdlib",
	reflect.TypeFor[ir.Symbol]():        "name link impl",
	reflect.TypeFor[ir.ImplFunc]():      "Type Interface Func",
	reflect.TypeFor[ir.Block]():         "pos id label instrs term owner fault faultPos hasFault stmts",
	reflect.TypeFor[ir.Region]():        "pos label blocks owner",
	reflect.TypeFor[ir.Func]():          "Region name sym next defs params types vars pipes",
	reflect.TypeFor[ir.Param]():         "Sym Temp Shape",
	reflect.TypeFor[ir.Var]():           "Name Temp Type Scope Decl",
	reflect.TypeFor[ir.StmtMark]():      "Index Pos Kind",
	reflect.TypeFor[ir.Module]():        "name funcs cells tests boot mainFailure mainExit bootDecl testBoots impls unretainedImpls displays rowDebugs equates hashes abstract lint",
	reflect.TypeFor[ir.Cell]():          "owner sym ty initializer",
	reflect.TypeFor[ir.TestCase]():      "name fn group",
	reflect.TypeFor[ir.TestGroup]():     "Boot Startup VirtualClock BootLine BootText",
	reflect.TypeFor[ir.Impl]():          "Method Type Func",
	reflect.TypeFor[ir.DisplayImpl]():   "Type Func",
	reflect.TypeFor[ir.BootDecl]():      "Boot Startup Scope Render Exit",
	reflect.TypeFor[ir.Type]():          "owner name form embeds conforms val",
	reflect.TypeFor[ir.Table]():         "types syms linker imports",
	reflect.TypeFor[ir.ValType]():       "kind sym elems names result spread layout",
	reflect.TypeFor[ir.Layout]():        "Fields Variants",
	reflect.TypeFor[ir.Variant]():       "Name Form Fields Spread",
	reflect.TypeFor[ir.Field]():         "Name Type",
	reflect.TypeFor[ir.Jump]():          "pos target",
	reflect.TypeFor[ir.Branch]():        "pos cond ifTrue ifFalse",
	reflect.TypeFor[ir.Return]():        "pos val hasVal ctl",
	reflect.TypeFor[ir.Arith]():         "pos dst lhs rhs op dom over",
	reflect.TypeFor[ir.Call]():          "pos dst form callee fn keyAt args tail crosses",
	reflect.TypeFor[ir.Concat]():        "pos dst parts",
	reflect.TypeFor[ir.Defer]():         "pos id call onError",
	reflect.TypeFor[ir.RunDefer]():      "pos id",
	reflect.TypeFor[ir.FuncValue]():     "pos dst body self keeps captures",
	reflect.TypeFor[ir.Assert]():        "pos dst subj kw text mismatch binding answer",
	reflect.TypeFor[ir.AssertBinding](): "Name Expr Val Stages",
	reflect.TypeFor[ir.AssertStage]():   "Text Val",
	reflect.TypeFor[ir.Record]():        "pos val kind text suppress before after",
	reflect.TypeFor[ir.Iter]():          "pos dst op over sig args",
	reflect.TypeFor[ir.Compare]():       "pos dst op shape lhs rhs rank",
	reflect.TypeFor[ir.Const]():         "pos dst kind num flt text typ big sum",
	reflect.TypeFor[ir.Bind]():          "pos dst src sym",
	reflect.TypeFor[ir.Match]():         "pos dst subj arg kind sym text idx embeds",
	reflect.TypeFor[ir.NoMatch]():       "pos",
	reflect.TypeFor[ir.Todo]():          "pos dst reason",
	reflect.TypeFor[ir.Unreachable]():   "pos dst reason",
	reflect.TypeFor[ir.Not]():           "pos dst val",
	reflect.TypeFor[ir.Proj]():          "pos dst subj kind sym text idx shape field embeds drop",
	reflect.TypeFor[ir.Make]():          "pos dst kind typ text names ops tail incl embeds",
	reflect.TypeFor[ir.Slot]():          "pos slot ty",
	reflect.TypeFor[ir.Store]():         "pos kind sym src",
	reflect.TypeFor[ir.Ref]():           "pos dst kind sym keeps",
	reflect.TypeFor[ir.Copy]():          "pos dst src",
	reflect.TypeFor[ir.Render]():        "pos dst src kind impls erased",
	reflect.TypeFor[ir.PartImpl]():      "Type Inst Fn",
	reflect.TypeFor[ir.Try]():           "pos src text",
	reflect.TypeFor[ir.Subtests]():      "pos rows row text name nameLine nameText",
	reflect.TypeFor[ir.CtlRead]():       "pos dst src part",
}

func TestImage_EveryNodeFieldIsEncoded(t *testing.T) {
	for rt, want := range encodedFields {
		var got []string
		for i := 0; i < rt.NumField(); i++ {
			got = append(got, rt.Field(i).Name)
		}
		if strings.Join(got, " ") != want {
			t.Errorf("ir.%s has fields %q; encode.go writes %q. Teach encode.go and decode.go the "+
				"change and bump ir.FormatVersion, then update this pin", rt.Name(), strings.Join(got, " "), want)
		}
	}
}
