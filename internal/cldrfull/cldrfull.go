// Package cldrfull compiles every locale's CLDR data into a binary:
// root.cldr and locales.cldr, which internal/cldrgen writes (`go generate
// ./internal/cldrfull`; cldrgen's TestGeneratedDataIsCurrent fails while
// either is stale).
//
// `nomi`, the language server and the tour link it, through vmhost: a
// program run in process gets its locales' data from here, cut to what its
// nomi.toml lists (Bundle), the same bundle `nomi build` writes into an
// image. A runner (nomi-vm, the wasm runners) must not link it: it reads the
// data its image carries, and a test in vmrunner holds it to that.
//
// Importing the package makes Full the data a machine given none reads
// (cldrdata.SetDefault).
package cldrfull

import (
	_ "embed"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/cldrdata"
	"github.com/nomi-language/nomi/internal/stdlocale"
)

// Resolver is the date-time pattern generator a bundle with skeletons
// resolves each one by (stdformat.ResolveSkeleton, which vmhost installs:
// stdformat's tests read this package, so it cannot import stdformat).
var Resolver func(d *cldrdata.Data, tag, skeleton string) string

//go:generate go run ../cldrgen/gen

//go:embed root.cldr
var rootBlob []byte

//go:embed locales.cldr
var localesBlob []byte

func init() { cldrdata.SetDefault(Full) }

// Full is every locale's data, decoded once.
var Full = sync.OnceValue(func() *cldrdata.Data {
	d, err := cldrdata.Decode(rootBlob, localesBlob)
	if err != nil {
		panic("cldrfull: the compiled-in CLDR data does not decode: " + err.Error())
	}
	return d
})

// Sizes are the compiled-in blobs' sizes in bytes.
func Sizes() (root, locales int) { return len(rootBlob), len(localesBlob) }

// Bundle is the data a program carries: locales (canonical tags; nil for
// every locale) cut to parts, as cldrdata.Data.Select writes it. skeletons,
// when not nil, are every skeleton the program formats dates with, whose
// patterns the bundle holds resolved for each locale in place of its
// available formats (cldrdata.Selection.Skeletons).
func Bundle(locales []string, parts cldrdata.Parts, skeletons []string) []byte {
	return selection(cldrdata.Selection{Locales: locales, Parts: parts, Skeletons: skeletons})
}

// WebBundle is the data a browser build's image carries: Bundle's, with
// the number and list records of the embedded locales alone, the rest
// named as in locale files.
func WebBundle(locales, embedded []string, parts cldrdata.Parts, skeletons []string) []byte {
	return selection(cldrdata.Selection{Locales: locales, Parts: parts, Embedded: embedded, Skeletons: skeletons})
}

// FileBundle is the data a browser build's locale file carries for
// locales: their number and list records, cut to parts.
func FileBundle(locales []string, parts cldrdata.Parts, skeletons []string) []byte {
	return selection(cldrdata.Selection{Locales: locales, Parts: parts, File: true, Skeletons: skeletons})
}

// Select is the bundle sel describes, over every locale's data: Bundle,
// WebBundle or FileBundle with the rest of sel's cuts (its Currencies).
func Select(sel cldrdata.Selection) []byte { return selection(sel) }

func selection(sel cldrdata.Selection) []byte {
	d := Full()
	sel.Chain = func(tag string) []string { return stdlocale.Fallbacks(d, tag) }
	sel.PluralChain = func(tag string) []string { return stdlocale.PluralFallbacks(d, tag) }
	sel.Resolve = Resolver
	if sel.Skeletons != nil && Resolver == nil {
		panic("cldrfull: a bundle with skeletons needs a Resolver")
	}
	return d.Select(sel)
}

var programData sync.Map // string -> func() *cldrdata.Data

// ForProgram is the data a program that lists locales (nil: none listed)
// runs with in process: every part of its bundle, decoded, shared by every
// program that lists the same locales.
func ForProgram(locales []string) *cldrdata.Data {
	if locales == nil {
		return Full()
	}
	key := strings.Join(locales, ",")
	load, _ := programData.LoadOrStore(key, sync.OnceValue(func() *cldrdata.Data {
		d, err := cldrdata.Decode(Bundle(locales, cldrdata.AllParts, nil))
		if err != nil {
			panic("cldrfull: a program's CLDR bundle does not decode: " + err.Error())
		}
		return d
	}))
	return load.(func() *cldrdata.Data)()
}
