package vmhost_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// `Codepoint.try_from` from a program outside std is an error: Codepoint is
// opaque, and the `try_from` the compiler provides for it builds one
// checking only Int64's range, so it is construction, private to
// std::code_points as `Codepoint(n)` is.
func TestLoad_CodepointTryFromOutsideStdIsRejected(t *testing.T) {
	for _, src := range []string{
		"fn main()\n    dbg Codepoint.try_from(65)\nend\n",
		"fn main()\n    f = Codepoint.try_from\n    dbg f(65)\nend\n",
		"fn main()\n    dbg Codepoint.unchecked(65)\nend\n",
	} {
		_, err := vmhost.Load(writeProgram(t, src))
		if err == nil {
			t.Fatalf("the front end admits a provided conversion of Codepoint outside std:\n%s", src)
		}
		if want := "constructs the opaque type 'Codepoint', whose construction is private to its defining module"; !strings.Contains(err.Error(), want) {
			t.Fatalf("error %q, want it to contain %q\n%s", err, want, src)
		}
	}
}

// `Int.to_codepoint` is the way in from an Int: `Some` for a Unicode scalar
// value, `None` for a surrogate, a value past 0x10FFFF and a negative one.
func TestRun_IntToCodepointChecksTheScalarValue(t *testing.T) {
	out, err := runVM(t, `import std::io

fn main()
    a = Int.to_codepoint(65)!
    io.print(a == 'A')
    io.print(Codepoint.to_int(a))
    io.print(Int.to_codepoint(0xD800) == None)
    io.print(Int.to_codepoint(0x110000) == None)
    io.print(Int.to_codepoint(-1) == None)
end
`)
	if err != nil {
		t.Fatalf("the program does not run: %v\n%s", err, out)
	}
	if want := "True\n65\nTrue\nTrue\nTrue\n"; out != want {
		t.Fatalf("output %q, want %q", out, want)
	}
}
