package analysis_test

import (
	"strings"
	"testing"
)

// A struct-shaped variant imported by name (`import
// std/http.Redirects.Follow`) builds the variant from a bare brace
// literal, as `Redirects.Follow{}` does. The checker typed `Follow{}`
// as the variant's constructor function and checked none of its fields.
func TestDrillThroughStructVariantLit_TypesAsTheEnum(t *testing.T) {
	_, errs := checkSourceWithStdlib(`import std::http.Redirects
import std::http.Redirects.Follow

fn main()
  a: Redirects = Follow{}
  b: Redirects = Follow{max: 3}
  _pair = (a, b)
end
`)
	if len(errs) != 0 {
		t.Fatalf("a bare imported struct variant literal must type as Redirects; got %v", errs)
	}
}

func TestDrillThroughStructVariantLit_ChecksFields(t *testing.T) {
	_, errs := checkSourceWithStdlib(`import std::http.Redirects.Follow

fn main()
  _a = Follow{max: "three"}
  _b = Follow{bogus: 1}
end
`)
	var mismatch, unknown bool
	for _, e := range errs {
		mismatch = mismatch || strings.Contains(e.Message, "max")
		unknown = unknown || strings.Contains(e.Message, "no field 'bogus' on variant Follow")
	}
	if !mismatch || !unknown {
		t.Fatalf("want a field type error on max and an unknown-field error on bogus; got %v", errs)
	}
}
