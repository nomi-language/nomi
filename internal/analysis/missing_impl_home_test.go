package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// The help for a missing impl says where its fix goes. A derive is written
// on the type's declaration, so for a type another file of the package
// declares the help names that file, and for a type the package does not
// declare it offers no derive.

const implHomeLib = `pub struct Label
    text: String
end
`

const implHomeMain = `fn show<T>(x: T) -> String where T: Display
    Display.to_string(x)
end

fn label() -> Label
    Label{text: "a"}
end

`

func TestMissingImplHelp_NamesTheFileOfATypeAnotherFileDeclares(t *testing.T) {
	const body = "    dbg show(label())\n"
	const want = "Label does not implement Display (required by `where T: Display`)"
	const help = "add `derive Display` to `Label` in `lib.nomi` or write an `impl Display for Label` block with `fn to_string(value: Label) -> String`"
	// In another file of the package, the help names that file.
	_, errs := opaqueProject(t, map[string]string{
		"lib.nomi":  implHomeLib,
		"main.nomi": "import lib.Label\n\n" + implHomeMain + "fn main()\n" + body + "end\n",
	})
	requireOneHelp(t, errs, want, help)
	// In the file of the error, it names none.
	_, errs = opaqueProject(t, map[string]string{
		"main.nomi": implHomeLib + "\n" + implHomeMain + "fn main()\n" + body + "end\n",
	})
	requireOneHelp(t, errs, want, strings.Replace(help, " in `lib.nomi`", "", 1))
}

// A demand the program settles once every file is checked (an
// interpolation, an operator) carries where its type is declared, so its
// help is written from the stored demand alone.
func TestMissingImplHelp_ADemandRecordsWhereItsTypeIsDeclared(t *testing.T) {
	const body = "    l = label()\n    dbg \"${l}\"\n    dbg l < l\n    r = Some(1)\n    dbg r < r\n"
	for _, tc := range []struct {
		name          string
		files         map[string]string
		file, typePkg string
	}{
		{"another file of the package", map[string]string{
			"lib.nomi":  implHomeLib,
			"main.nomi": "import lib.Label\n\n" + implHomeMain + "fn main()\n" + body + "end\n",
		}, "lib.nomi", ""},
		{"the demanding file", map[string]string{
			"main.nomi": implHomeLib + "\n" + implHomeMain + "fn main()\n" + body + "end\n",
		}, "", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, _ := opaqueProject(t, tc.files)
			for _, iface := range []string{"Display", "Comparable"} {
				recs := fa.ImplManifest[iface]["Label"]
				if len(recs) == 0 {
					t.Fatalf("no demand of %s for Label is recorded", iface)
				}
				for _, rec := range recs {
					if rec.TypeFile != tc.file || rec.TypePackage != tc.typePkg {
						t.Errorf("the %s demand records the type in file %q of package %q, want %q and %q",
							iface, rec.TypeFile, rec.TypePackage, tc.file, tc.typePkg)
					}
				}
			}
			// A std type's demand names std as its package.
			for _, rec := range fa.ImplManifest["Comparable"]["Option"] {
				if rec.TypeFile != "" || rec.TypePackage != "std" {
					t.Errorf("the demand for Option records file %q of package %q, want std's", rec.TypeFile, rec.TypePackage)
				}
			}
		})
	}
}

// A std type is no type of the program's: the help offers no derive, in a
// file that declares types of its own or not.
func TestMissingImplHelp_OffersNoDeriveForAStdType(t *testing.T) {
	_, errs := opaqueProject(t, map[string]string{
		"lib.nomi": implHomeLib,
		"main.nomi": "import\n    lib.Label\n    std::http.Request\nend\n\n" + implHomeMain +
			"fn f(r: Request) -> String\n    show(r)\nend\n\nfn main()\n    dbg label().text\nend\n",
	})
	requireOneHelp(t, errs, "Request does not implement Display (required by `where T: Display`)",
		"only std can implement `Display` for `Request`; wrap it in a type of your own that implements `Display`")
}

// A package may implement an interface it declares for any type (spec §12
// *Foreign Types*), so a std or built-in type that lacks one is helped with
// the impl block, by a bound's check and by a demand settled once every file
// is checked, which read one answer (implWriters).
func TestMissingImplHelp_AStdTypeUnderThePackagesOwnInterface(t *testing.T) {
	const decls = `import std::duration.Duration

interface Show
    fn show(value: self) -> String
end

fn shown<T>(x: T) -> String where T: Show
    Show.show(x)
end

fn quarter() -> Duration
    Duration"15m"
end

`
	// check answers the file's errors and the missing impls the program
	// settles once every file is checked.
	check := func(t *testing.T, src string) []analysis.TypeError {
		fa, errs := opaqueProject(t, map[string]string{"main.nomi": src})
		return append(errs, analysis.FinalizeCoherence(fa)...)
	}
	for _, tc := range []struct{ name, body, want, help string }{
		{"a std type, at a bound", "dbg shown(quarter())", "Duration does not implement Show (required by `where T: Show`)",
			"write an `impl Show for Duration` block with `fn show(value: Duration) -> String`"},
		{"a std type, at a call of the interface's function", "dbg Show.show(quarter())",
			"no impl of `Show` for `Duration` (required by the call `Show.show`)", "write an `impl Show for Duration` block"},
		{"a built-in type, at a bound", "dbg shown(5)", "Int does not implement Show (required by `where T: Show`)",
			"write an `impl Show for Int` block with `fn show(value: Int) -> String`"},
		{"a built-in type, at a call of the interface's function", "dbg Show.show(5)",
			"no impl of `Show` for `Int` (required by the call `Show.show`)", "write an `impl Show for Int` block"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := check(t, decls+"fn main()\n    "+tc.body+"\nend\n")
			requireOneHelp(t, errs, tc.want, tc.help)
			for _, h := range withoutUnusedBindingErrors(errs)[0].Hints {
				if strings.Contains(h, "can implement") {
					t.Errorf("the help %q says another package writes an impl of the package's own interface", h)
				}
			}
		})
	}
	// The impl the help names is one the package may write.
	errs := check(t, decls+
		"impl Show for Duration\n    fn show(value: Duration) -> String\n        \"${Duration.as_millis(value)}\"\n    end\nend\n\n"+
		"fn main()\n    dbg shown(quarter())\n    dbg Show.show(quarter())\nend\n")
	if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
		t.Fatalf("the checker rejects the impl the help names: %v", errs)
	}
}

// requireOneHelp requires errs to be the one error want, with help among
// its hints, and only that hint offering a derive.
func requireOneHelp(t *testing.T, errs []analysis.TypeError, want, help string) {
	t.Helper()
	errs = withoutUnusedBindingErrors(errs)
	if len(errs) == 0 {
		t.Fatalf("the checker admits this; want %q", want)
	}
	if len(errs) != 1 || errs[0].Message != want {
		t.Fatalf("errors %v, want the one %q", errs, want)
	}
	if !slices.Contains(errs[0].Hints, help) {
		t.Errorf("help %q, want it to hold %q", errs[0].Hints, help)
	}
	for _, h := range errs[0].Hints {
		if h != help && strings.Contains(h, "derive") {
			t.Errorf("the help %q offers a derive beside %q", h, help)
		}
	}
}
