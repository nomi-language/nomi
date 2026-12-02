package format

import "testing"

// A percent literal prints as written, `_` separators and all, in expression
// and pattern position and under a minus, and the output is a fixed point.
func TestFormat_PercentLiteralsKeepTheirSpelling(t *testing.T) {
	src := "fn f(x: Decimal) -> List<Decimal>\n" +
		"  a = 1_000%   *   x\n" +
		"  b = -(12.5%)\n" +
		"  c = [ 10%,20% ]\n" +
		"  case x\n" +
		"    50% -> [a]\n" +
		"    -25% -> [b]\n" +
		"    _ -> c\n" +
		"  end\n" +
		"end\n"
	want := "fn f(x: Decimal) -> List<Decimal>\n" +
		"    a = 1_000% * x\n" +
		"    b = -12.5%\n" +
		"    c = [10%, 20%]\n" +
		"\n" +
		"    case x\n" +
		"        50%  -> [a]\n" +
		"        -25% -> [b]\n" +
		"        _    -> c\n" +
		"    end\n" +
		"end\n"
	got, err := Format(src)
	if err != nil {
		t.Fatal(err)
	}
	if got != want {
		t.Fatalf("Format =\n%s\nwant\n%s", got, want)
	}
	again, err := Format(got)
	if err != nil {
		t.Fatal(err)
	}
	if again != got {
		t.Fatalf("the output is not a fixed point:\n%s", again)
	}
}
