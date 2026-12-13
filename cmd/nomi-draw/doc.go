// Command nomi-draw is the tour's drawing runner: the small WebAssembly
// module that runs a block's programs that draw on the page's canvases,
// and those that hand the page one sound (std::sound's `play`), which it
// passes on to the page as the program hands it over.
// Built with GOOS=js GOARCH=wasm, it puts one object on the worker's
// global scope:
//
//	nomiDrawRunner.draw(pictures) -> [{ key, pointer, button, ... }, ...] // start a block's pictures (draw.go)
//	nomiDrawRunner.still(context, frame) -> string (error)             // draw a recorded frame
//
// The page's worker (tour/src/lib/run-worker.js) holds two Go instances.
// The compiler (cmd/nomi-wasm) checks, lowers and runs every block, and
// holds the stdlib's analysis and lowering, about 300 MB of heap. A js/wasm
// program has one thread, so a program that drew there and allocated as it
// played made the collector mark all of that on the program's own thread,
// a third of a second every few seconds. This module links the VM, rt,
// std's adapters, internal/stdcanvas and vmrunner, and no front end
// (deps_test.go holds that), so its heap is the running program's own, a
// few megabytes, and a collection takes milliseconds. It collects when
// the heap has grown fourfold (main.go says why).
//
// The worker loads it the first time a page draws, so a page that is only
// read never fetches it. A page draws a recorded frame from a list of what
// still did to draw it, which the site's build records by calling still
// under Node on a context that keeps each call (tour/prehighlight.mjs);
// the worker calls still itself only for a frame with no list, as under
// the dev server. For each picture
// the compiler compiles the block to the image `nomi build` would append
// to a runner (its nomiBuildPicture, vmhost.Program.RunImage) and hands it
// over with the files the block starts with; draw boots the image with
// vmrunner on the picture's canvas (stdcanvas.Browser), on one clock with
// the block's other pictures, and runs its main again from its start for
// a seek back. When main has returned it tells the page, and the compiler
// runs the block's tests (its nomiPictureEnd). One instance serves every
// run of the page: a run's values are garbage once it returns, and a
// collection after the book's last game is stopped leaves about 1 MB.
//
//	GOOS=js GOARCH=wasm go build -o nomi-draw.wasm ./cmd/nomi-draw
//
// scripts/build-tour-wasm.sh builds it so, and stages it gzipped beside
// the compiler's module as nomi-draw.wasm.gz.
package main
