package main

import "github.com/nomi-language/nomi/vmhost"

// blocks is what the compiler keeps of the sources the page asks about,
// so one load of a block (vmhost.OpenMarked) serves its marks and its run:
//
//   - The effect calls of up to maxReaches sources, by source. A block's
//     tokens are asked for when it scrolls into view, and its hovers after,
//     so each block is loaded once for them until the visitor edits a tab.
//     It starts again when it would hold more.
//   - The block loaded last, until a run takes it (program) or another
//     source is loaded. A loaded program is large, so there is one, and it
//     is let go before the next source loads. The page asks for a source's
//     tokens just before it runs or builds it, so that call finds it here.
//
// No program runs twice: its in-memory files keep what a run wrote.
type blocks struct {
	// dir is where a block that names packages is written (projectDir).
	dir     string
	reaches map[string][]vmhost.ReachedCall
	// source is the source block was opened from; block is nil when none
	// is kept.
	source string
	block  *vmhost.MarkedBlock
}

// maxReaches is how many sources' calls blocks keeps: more than a page's
// blocks.
const maxReaches = 64

func newBlocks(dir string) *blocks {
	return &blocks{dir: dir, reaches: map[string][]vmhost.ReachedCall{}}
}

// take is the block of src, the kept one or a new one not loaded yet. None
// is kept after it, so a load that panics leaves none behind.
func (k *blocks) take(src string) *vmhost.MarkedBlock {
	b, source := k.block, k.source
	k.source, k.block = "", nil
	if b == nil || source != src {
		b = vmhost.OpenMarked(src, k.dir)
	}
	return b
}

// keep is b, opened from src, as the block kept.
func (k *blocks) keep(src string, b *vmhost.MarkedBlock) {
	k.source, k.block = src, b
}

// reached is src's effect calls (vmhost.MarkedBlock.Reached), nil when an
// error is outside every declaration.
func (k *blocks) reached(src string) []vmhost.ReachedCall {
	if calls, done := k.reaches[src]; done {
		return calls
	}
	if len(k.reaches) >= maxReaches {
		clear(k.reaches)
	}
	b := k.take(src)
	calls, _ := b.Reached()
	k.keep(src, b)
	k.reaches[src] = calls
	return calls
}

// program is src's program and whether it has tests
// (vmhost.MarkedBlock.Program), for a run with the options run. runs says
// the caller runs its main or its tests; one that builds its image alone
// passes false. The block stays kept only while nothing will run its
// program: one with tests goes to its caller either way, which runs them
// when the picture ends.
func (k *blocks) program(src string, runs bool, run ...vmhost.Option) (*vmhost.Program, bool, error) {
	b := k.take(src)
	p, hasTests, err := b.Program(run...)
	if err != nil || !runs && !hasTests {
		k.keep(src, b)
	}
	return p, hasTests, err
}
