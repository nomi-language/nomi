package analysis_test

import (
	"fmt"
	"strings"
	"testing"
)

// A pattern that names a variant of an enum which embeds an opaque type
// takes that type apart, and outside the type's file it may not (spec §4
// *Opaque distinct types*): every spelling that reads the inside is refused
// once, at the pattern, with the error the type's own pattern has there. A
// pattern that reads nothing of the inside tests the variant alone.

const opaquePatternLib = `pub opaque type Meters Int end

pub opaque struct Box
    w: Int
    h: Int
end

pub opaque type Pair (Int, Int) end

pub opaque type Ids List<Int> end

pub opaque type Path Vector<Int> end

pub opaque type Tags Set<String> end

pub opaque type Kvs Map<String, Int> end

pub fn meters(n: Int) -> Meters
    Meters(n)
end
`

const opaquePatternHead = `import lib.{self, Box, Ids, Kvs, Meters, Pair, Path, Tags}

enum Len
    embeds Meters
    embeds Box
    embeds Pair
    embeds Ids
    embeds Path
    embeds Tags
    embeds Kvs
    Zero
end

`

func TestOpaque_APatternReadsNoEmbeddedOpaqueTypeOutsideItsFile(t *testing.T) {
	for _, tc := range []struct{ name, body, opaque string }{
		{"a dot-leading variant's payload", "    case l\n        .Meters(n) -> n\n        _          -> 0\n    end", "Meters"},
		{"a qualified variant's payload", "    case l\n        Len.Meters(n) -> n\n        _             -> 0\n    end", "Meters"},
		{"a pattern if", "    if Len.Meters(n) = l then n else 0", "Meters"},
		{"a binding with else", "    .Meters(n) = l else return 0\n    n", "Meters"},
		{"a literal payload in an is test", "    if l is .Meters(5) then 1 else 0", "Meters"},
		{"a payload under as", "    case l\n        .Meters(n) as whole -> n + size(whole)\n        _                   -> 0\n    end", "Meters"},
		{"a struct's fields", "    case l\n        .Box{w:} -> w\n        _        -> 0\n    end", "Box"},
		{"a qualified struct's fields", "    case l\n        Len.Box{w: 1, h:} -> h\n        _                 -> 0\n    end", "Box"},
		{"a struct's record payload", "    case l\n        .Box({w:, h:}) -> w + h\n        _              -> 0\n    end", "Box"},
		{"a tuple's elements", "    case l\n        .Pair(a, b) -> a + b\n        _           -> 0\n    end", "Pair"},
		{"a tuple's payload", "    case l\n        .Pair((a, b)) -> a + b\n        _             -> 0\n    end", "Pair"},
		{"a list's elements", "    case l\n        .Ids[x, ..] -> x\n        _           -> 0\n    end", "Ids"},
		{"a list's payload", "    case l\n        .Ids(xs) -> List.length(xs)\n        _        -> 0\n    end", "Ids"},
		{"a vector's elements", "    case l\n        .Path[x, ..] -> x\n        _            -> 0\n    end", "Path"},
		{"a set's elements", "    case l\n        .Tags[\"a\", ..] -> 1\n        _              -> 0\n    end", "Tags"},
		{"a map's entries", "    case l\n        .Kvs{\"a\" => v} -> v\n        _              -> 0\n    end", "Kvs"},
		{"nested in another pattern", "    case Some(l)\n        Some(.Meters(n)) -> n\n        _                -> 0\n    end", "Meters"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			main := strings.Replace(opaquePatternHead, "{self, ", "{", 1) + "fn size(l: Len) -> Int\n    _ = l\n    0\nend\n\nfn f(l: Len) -> Int\n" + tc.body + "\nend\n"
			_, errs := opaqueProject(t, map[string]string{"lib.nomi": opaquePatternLib, "main.nomi": main})
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this, and the pattern reads inside the opaque %s", tc.opaque)
			}
			want := "cannot destructure opaque type '" + tc.opaque + "' outside `lib.nomi`"
			if len(errs) != 1 || errs[0].Message != want {
				msgs := make([]string, len(errs))
				for i, e := range errs {
					msgs[i] = fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message)
				}
				t.Fatalf("want the one error %q, got:\n  %s", want, strings.Join(msgs, "\n  "))
			}
		})
	}
}

// A pattern that reads nothing of the inside is no destructuring: `_` for
// the payload, a struct pattern of no fields, a name for an embedded struct
// (the struct itself, whose inside stays closed), and the narrowing of the
// subject to the embedded type.
func TestOpaque_APatternTestsAnEmbeddedOpaqueVariantOutsideItsFile(t *testing.T) {
	main := opaquePatternHead + `fn kind(l: Len) -> String
    case l
        .Meters(_) -> "meters"
        .Box{}     -> "box"
        .Pair(_)   -> "pair"
        .Ids(_)    -> "ids"
        .Path(_)   -> "path"
        .Tags(_)   -> "tags"
        .Kvs(_)    -> "kvs"
        .Zero      -> "zero"
    end
end

fn whole(l: Len) -> Option<Box>
    case l
        .Box(b) -> Some(b)
        _       -> None
    end
end

fn narrowed(value: Len) -> Meters
    case value
        .Meters(_) -> value
        _          -> lib.meters(0)
    end
end

fn meters?(l: Len) -> Bool
    l is Len.Meters(_)
end
`
	_, errs := opaqueProject(t, map[string]string{"lib.nomi": opaquePatternLib, "main.nomi": main})
	if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
		t.Fatalf("the checker rejects a pattern that reads nothing of the opaque type: %v", errs)
	}
}

// In the opaque type's own file every form takes it apart.
func TestOpaque_APatternReadsAnEmbeddedOpaqueTypeInItsFile(t *testing.T) {
	lib := opaquePatternLib + `
enum Len
    embeds Meters
    embeds Box
    embeds Pair
    embeds Ids
    embeds Kvs
    Zero
end

fn inside(l: Len) -> Int
    case l
        .Meters(n)     -> n
        .Box{w:, h:}   -> w + h
        .Pair(a, b)    -> a + b
        .Ids[x, ..]    -> x
        .Kvs{"a" => v} -> v
        _              -> 0
    end
end
`
	_, errs := opaqueProject(t, map[string]string{"lib.nomi": lib, "main.nomi": "import lib\n\nfn main()\n    _ = lib.meters(1)\nend\n"})
	if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
		t.Fatalf("the checker rejects a pattern in the opaque type's own file: %v", errs)
	}
}
