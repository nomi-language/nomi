package irbuild

import (
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// embeddedFiles lowers the files an `embed` declaration holds (spec §18
// *Embedded files*): a `List<#(String, Bytes)>` of each file's path and
// contents, every one a constant, which std/embed's private constructor
// makes the declaration's `Files` of. The contents are ConstBytes, so the
// image carries them and the program reads no file for them. The `once`
// the declaration expands into is lowered only when the program reaches
// it, so a pruned image holds the bytes of the embeds it uses alone.
func (bl *irScalarBuilder) embeddedFiles(t *ast.EmbeddedFiles) (ir.Temp, kind, bool, bool) {
	if len(t.Files) == 0 {
		// The front end reports an `embed` that matched nothing.
		irDeclineNote("an `embed` with no files")
		return ir.NoTemp, kindInvalid, false, false
	}
	pos := bl.g.irNodePos(t)
	elem := bl.g.tupleKind([]kind{kindString, irBytesKind()})
	values := make([]ir.Temp, len(t.Files))
	for i, f := range t.Files {
		p := ir.NewString(pos, bl.f.NewTemp(), f.Path)
		bl.b.Append(p)
		data := ir.NewBytes(pos, bl.f.NewTemp(), f.Data)
		bl.b.Append(data)
		tuple := ir.NewMakeTuple(pos, bl.f.NewTemp(), []ir.Temp{p.Dst(), data.Dst()})
		bl.b.Append(tuple)
		bl.side(tuple.Dst(), irScalarSide{k: elem})
		values[i] = tuple.Dst()
	}
	k := bl.g.listKind(elem)
	n := ir.NewMakeList(pos, bl.f.NewTemp(), values, ir.NoTemp)
	bl.b.Append(n)
	bl.side(n.Dst(), irScalarSide{k: k})
	return n.Dst(), k, false, true
}
