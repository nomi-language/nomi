package format

import "testing"

// A capture's parenthesized body keeps its parentheses under `must` and
// `try`: `&must ("")` is the capture of an unwrapped parenthesized body.
func TestFormat_CaptureBodyKeepsParensUnderKeywords(t *testing.T) {
	src := "fn main()\n" +
		"    a = &must (\"\")\n" +
		"    b = &try (x)\n" +
		"    c = try (&must (\"\"))\n" +
		"    d = &must f(&1)\n" +
		"    e = &(not x)\n" +
		"end\n"
	formatsKeepingMeaning(t, src, src)
}
