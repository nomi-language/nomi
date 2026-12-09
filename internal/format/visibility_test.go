package format

import "testing"

// The formatter prints `private` where `pub` goes, on every declaration
// that takes a modifier, and keeps it through a second pass.
func TestFormat_PrivateOnEveryDeclaration(t *testing.T) {
	roundTrip(t, "private fn helper(n: Int) -> Int\n"+"    n + 1\n"+"end\n"+"\n"+"private struct Point\n"+"    x: Int\n"+"\n"+"    private fn origin() -> Point\n"+"        Point{x: 0}\n"+"    end\n"+"\n"+"    private once zero: Int = 0\n"+"end\n"+"\n"+"private opaque struct Token\n"+"    raw: String\n"+"end\n"+"\n"+"private enum Kind\n"+"    A\n"+"    B\n"+"end\n"+"\n"+"private type Meters Int end\n"+"\n"+"private opaque type Secret Int end\n"+"\n"+"private subtype Small Int\n"+"    when fn n -> n < 10\n"+"end\n"+"\n"+"private interface Shape\n"+"    fn area(s: self) -> Int\n"+"end\n"+"\n"+"private typealias Count Int\n"+"\n"+"private once limit: Int = 3\n"+"\n"+"private host fn now() -> Int\n"+"\n"+"private host type Handle end\n"+"\n"+"private phrase greeting `Hello`\n")
}

// Extra spaces after `private` collapse to one, as after `pub`.
func TestFormat_PrivateSpacing(t *testing.T) {
	got, err := Format("private   fn f() -> Int\n    1\nend\n")
	if err != nil {
		t.Fatal(err)
	}
	if want := "private fn f() -> Int\n    1\nend\n"; got != want {
		t.Errorf("got %q, want %q", got, want)
	}
}
