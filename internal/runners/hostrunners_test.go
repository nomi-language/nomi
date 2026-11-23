package runners

import (
	"bytes"
	"compress/gzip"
	"net/http/httptest"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

func gzipped(t *testing.T, data string) []byte {
	t.Helper()
	var buf bytes.Buffer
	zw := gzip.NewWriter(&buf)
	if _, err := zw.Write([]byte(data)); err != nil {
		t.Fatal(err)
	}
	if err := zw.Close(); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

// carryRunners stands in the runners a release nomi carries, the full one
// reading "plain runner" and the lean one "lean runner", and answers a
// pointer to the count of runners unpacked.
func carryRunners(t *testing.T) *int {
	t.Helper()
	oldRunners, oldUnpack := embeddedRunners, unpackRunner
	t.Cleanup(func() { embeddedRunners, unpackRunner = oldRunners, oldUnpack })
	embeddedRunners = map[string][]byte{
		"nomi-vm":       gzipped(t, "plain runner"),
		"nomi-vm-nonet": gzipped(t, "lean runner"),
	}
	unpacked := new(int)
	unpackRunner = func(gz []byte, bin string) error {
		*unpacked++
		return oldUnpack(gz, bin)
	}
	return unpacked
}

// countingRelease serves nothing and counts the requests it gets.
func countingRelease(t *testing.T) *fakeRelease {
	t.Helper()
	rel := &fakeRelease{files: map[string][]byte{}}
	srv := httptest.NewServer(rel)
	t.Cleanup(srv.Close)
	t.Setenv(releaseBaseURLEnv, srv.URL)
	return rel
}

// TestEmbeddedRunner_TheHostTargetUsesTheCarriedRunner: a release nomi
// building for its own platform takes the runner it carries, with nothing
// beside it and no request to the release, unpacks it into the release's
// runner cache once, and takes the cached one after that. A runner that does
// not come from its commit beside it is not consulted.
func TestEmbeddedRunner_TheHostTargetUsesTheCarriedRunner(t *testing.T) {
	host := Target{GOOS: runtime.GOOS, GOARCH: runtime.GOARCH}
	r := standInReleaseOn(t, host)
	unpacked := carryRunners(t)
	rel := countingRelease(t)
	// A sibling that is not a Go binary is refused when it is looked at.
	if err := os.WriteFile(filepath.Join(r.dir, exeName("nomi-vm-nonet", host.GOOS)), []byte("an older nomi-vm"), 0o755); err != nil {
		t.Fatal(err)
	}
	dir := filepath.Join(r.cache, "nomi-vm", "v9.9.9", host.GOOS+"_"+host.GOARCH)
	for _, c := range []struct {
		v        Variant
		contents string
		unpacked int
	}{
		{Variant{NoNetwork: true}, "lean runner", 1},
		{Variant{NoNetwork: true}, "lean runner", 1},
		{Variant{}, "plain runner", 2},
		{Variant{}, "plain runner", 2},
	} {
		got, err := Runner(host, c.v, nil)
		if err != nil {
			t.Fatalf("%s: %v", c.v.BinaryName(), err)
		}
		want := filepath.Join(dir, exeName(c.v.BinaryName(), host.GOOS))
		if data, _ := os.ReadFile(got); got != want || string(data) != c.contents {
			t.Fatalf("%s: got %s holding %q, want %s holding %q", c.v.BinaryName(), got, data, want, c.contents)
		}
		if *unpacked != c.unpacked {
			t.Fatalf("%s: %d runners unpacked, want %d", c.v.BinaryName(), *unpacked, c.unpacked)
		}
	}
	if n := rel.requests.Load(); n != 0 {
		t.Fatalf("the release was asked %d time(s)", n)
	}
	r.noGoRan(t)
}

// TestEmbeddedRunner_AnotherTargetDownloads: the runners a release nomi
// carries are its own platform's, so another target's runner is downloaded
// from its runners archive, and std/compiler's runner for its own platform
// from the compiler archive. Nothing is unpacked.
func TestEmbeddedRunner_AnotherTargetDownloads(t *testing.T) {
	cross := Target{"linux", "amd64"}
	if runtime.GOOS == cross.GOOS && runtime.GOARCH == cross.GOARCH {
		cross = Target{"linux", "arm64"}
	}
	r := standInReleaseOn(t, cross)
	unpacked := carryRunners(t)
	archive := "nomi_v9.9.9_" + cross.GOOS + "_" + cross.GOARCH + "_runners.tar.gz"
	data := tarGz(t, map[string][]byte{"./nomi-vm": []byte("plain runner"), "./nomi-vm-nonet": []byte("lean runner")})
	rel := &fakeRelease{files: map[string][]byte{
		"/v9.9.9/" + archive:                []byte(data),
		"/v9.9.9/nomi_v9.9.9_checksums.txt": []byte(sha(data) + "  ./" + archive + "\n"),
	}}
	srv := httptest.NewServer(rel)
	t.Cleanup(srv.Close)
	t.Setenv(releaseBaseURLEnv, srv.URL)
	var progress bytes.Buffer
	got, err := Runner(cross, Variant{NoNetwork: true}, &progress)
	if err != nil {
		t.Fatal(err)
	}
	if data, _ := os.ReadFile(got); string(data) != "lean runner" || !strings.Contains(progress.String(), srv.URL+"/v9.9.9/"+archive) {
		t.Fatalf("got %s holding %q after %q, want the download from %s", got, data, progress.String(), archive)
	}
	if *unpacked != 0 {
		t.Fatalf("%d runners unpacked for another platform", *unpacked)
	}
	r.noGoRan(t)
}

// TestEmbeddedRunner_StdCompilerIsNotCarried: std/compiler's runner is not
// among those a release nomi carries, so even for its own platform it is
// fetched from the compiler archive.
func TestEmbeddedRunner_StdCompilerIsNotCarried(t *testing.T) {
	host := Target{GOOS: runtime.GOOS, GOARCH: runtime.GOARCH}
	r := standInReleaseOn(t, host)
	unpacked := carryRunners(t)
	rel := countingRelease(t)
	_, err := Runner(host, Variant{Compiler: true}, nil)
	if want := "nomi_v9.9.9_" + host.GOOS + "_" + host.GOARCH + "_compiler"; err == nil || !strings.Contains(err.Error(), want) {
		t.Fatalf("got %v, want a failed download naming %s", err, want)
	}
	if *unpacked != 0 || rel.requests.Load() == 0 {
		t.Fatalf("%d runners unpacked and %d requests, want none unpacked and the release asked", *unpacked, rel.requests.Load())
	}
	r.noGoRan(t)
}

// TestRunner_StdCompilerHasNoLeanRunner: the runners come in two tiers and
// std/compiler's is the full one, so asking for a lean one is refused before
// anything is looked up.
func TestRunner_StdCompilerHasNoLeanRunner(t *testing.T) {
	_, err := Runner(Target{"linux", "amd64"}, Variant{Compiler: true, NoNetwork: true}, nil)
	want := "std/compiler's runner has no lean variant: a program that imports std/compiler is appended to nomi-vm-compiler"
	if err == nil || err.Error() != want {
		t.Fatalf("got %v, want %q", err, want)
	}
}
