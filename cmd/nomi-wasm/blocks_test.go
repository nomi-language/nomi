//go:build !(js && wasm)

package main

import (
	"bytes"
	"context"
	"fmt"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// What blocks keeps and lets go is held here on the host. That the answers
// the module gives the page through it are right is held by vmhost's
// TestTourWasm tests, which run the module, and that one opened block
// lowers once by its TestOpenMarked_MarksThenBuildLowersOnce.

const (
	plainBlock  = "import std::io\n\nfn main()\n    io.print(\"plain\")\nend\n"
	testedBlock = plainBlock + "\ntest \"one\"\n    assert 1 == 1\nend\n"
	brokenBlock = "fn main()\n    missing()\nend\n"
)

// program asks k for src's program and fails when it does not load.
func program(t *testing.T, k *blocks, src string, runs bool) *vmhost.Program {
	t.Helper()
	p, _, err := k.program(src, runs)
	if err != nil {
		t.Fatal(err)
	}
	return p
}

// A build after the marks uses the block the marks loaded and leaves it
// kept, so a rebuild has the same program. A run takes the block, so the
// next run has a program of its own.
func TestBlocks_ABuildLeavesTheBlockAndARunTakesIt(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	k := newBlocks(t.TempDir())
	if len(k.reached(plainBlock)) == 0 {
		t.Fatal("a block that prints has no marks")
	}
	marked := k.block
	if marked == nil {
		t.Fatal("the marks keep no block")
	}
	built := program(t, k, plainBlock, false)
	if k.block != marked {
		t.Error("a build does not leave the block the marks loaded")
	}
	if program(t, k, plainBlock, false) != built {
		t.Error("a rebuild loads the block again")
	}
	if program(t, k, plainBlock, true) != built {
		t.Error("a run after a build loads the block again")
	}
	if k.block != nil {
		t.Error("a block is kept after a run took its program")
	}
	if program(t, k, plainBlock, true) == built {
		t.Error("a program runs twice")
	}
}

// A picture with tests keeps its program until it ends, and it is the only
// one that does.
func TestBlocks_ABuildWithTestsTakesTheBlock(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	k := newBlocks(t.TempDir())
	k.reached(testedBlock)
	program(t, k, testedBlock, false)
	if k.block != nil {
		t.Error("the block of a picture with tests is kept beside its program")
	}
}

// One block is kept, the last loaded; a source's calls outlive it, up to
// maxReaches sources.
func TestBlocks_KeepsOneBlockAndTheCallsOfMany(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	k := newBlocks(t.TempDir())
	k.reached(plainBlock)
	k.reached(testedBlock)
	last := k.block
	if k.source != testedBlock {
		t.Fatal("the block kept is not the last source's")
	}
	if len(k.reached(plainBlock)) == 0 || k.block != last {
		t.Error("asking again for an earlier source's calls loads it again")
	}
	for i := range maxReaches {
		k.reached(fmt.Sprintf("fn (%d", i))
		if len(k.reaches) > maxReaches {
			t.Fatalf("blocks keeps the calls of %d sources, want at most %d", len(k.reaches), maxReaches)
		}
	}
	if _, done := k.reaches[plainBlock]; done {
		t.Error("the calls did not start again past maxReaches sources")
	}
}

// A block that does not compile answers its error on every run, from the
// one load its marks made.
func TestBlocks_ABlockThatDoesNotCompileIsLoadedOnce(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	_, _, want := vmhost.LoadMarked(brokenBlock, t.TempDir())
	if want == nil {
		t.Fatal("the front end accepts the block, so this test holds nothing")
	}
	k := newBlocks(t.TempDir())
	k.reached(brokenBlock)
	marked := k.block
	for range 2 {
		if _, _, err := k.program(brokenBlock, true); err == nil || err.Error() != want.Error() {
			t.Errorf("the run answers %v, want %v", err, want)
		}
		if k.block != marked {
			t.Error("a run that did not start does not leave the block")
		}
	}
}

// Every run starts from the files the block shows, whatever a run before
// it wrote.
func TestBlocks_EveryRunStartsFromTheBlocksFiles(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	src := "// FILE: main.nomi\n" + `import
    std::fs
    std::io
end

fn main()
    io.print(Debug.inspect(fs.read_text("notes.txt")))
    _ = fs.write_text("notes.txt", "changed")
end
` + "// FILE: notes.txt\nshown\n"
	k := newBlocks(t.TempDir())
	k.reached(src)
	var outs [2]bytes.Buffer
	for i := range outs {
		if err := program(t, k, src, true).Run(context.Background(), &outs[i], nil, false); err != nil {
			t.Fatal(err)
		}
	}
	if first := outs[0].String(); first != outs[1].String() || !bytes.Contains(outs[0].Bytes(), []byte("shown")) {
		t.Errorf("the runs print %q and %q, want the file as the block shows it from both", first, outs[1].String())
	}
}
