package format

import "testing"

// A capture's parenthesized body keeps its parentheses under `must` and
// `try`, written either way: `&must ("")` is the capture of an unwrapped
// parenthesized body, which `&("")!` writes too.
func TestFormat_CaptureBodyKeepsParensUnderPostfixMarks(t *testing.T) {
	src := "fn main()\n" +
		"    a = &(\"\")!\n" +
		"    b = &(x)?\n" +
		"    c = (&(\"\")!)?\n" +
		"    d = &f(&1)!\n" +
		"    e = &(not x)\n" +
		"end\n"
	want := "fn main()\n" +
		"    a = &must (\"\")\n" +
		"    b = &try (x)\n" +
		"    c = try (&must (\"\"))\n" +
		"    d = &must f(&1)\n" +
		"    e = &(not x)\n" +
		"end\n"
	formatsKeepingMeaning(t, src, want)
	formatsKeepingMeaning(t, want, want)
}
