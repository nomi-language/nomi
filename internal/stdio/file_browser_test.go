//go:build js && wasm

package stdio

import (
	"testing"

	"github.com/nomi-language/nomi/rt"
)

// Run under js/wasm by TestBrowserBuild_FileAccessRefuses.
func TestBrowser_FileAccessRefuses(t *testing.T) {
	want := func(op string) rt.IOError {
		return rt.IOError{Tag: rt.TagIOUnsupported, Operation: op, Target: "js/wasm"}
	}
	if r := ReadFile("/etc/hosts"); r.Tag != rt.TagErr || r.Err != want("io.read_file") {
		t.Fatalf("ReadFile = %+v, want Unsupported", r)
	}
	if r := WriteFile("/tmp/x", "y"); r.Tag != rt.TagErr || r.Err != want("io.write_file") {
		t.Fatalf("WriteFile = %+v, want Unsupported", r)
	}
}
