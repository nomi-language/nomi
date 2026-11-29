// Package tourpackages is the packages the tour's examples import beside std,
// linked into the tour's wasm (cmd/nomi-wasm) and into every test that
// runs the tour's blocks.
//
// Every runner of tour blocks (cmd/nomi-wasm, vmhost's TestTourDoctests and
// TestTourWasmAnswersTheTourBlocks, the expectation and VM harnesses) loads
// a block through Source and vmhost.LoadMarked, and every run held to a
// record draws on Screen. How a block's files, data files, packages and
// sibling projects load is in vmhost.LoadMarked and vmhost.BlockFiles; how
// a `tool:` step runs is in vmhost.ToolMarked; how the page shows and runs
// a block is in tour/README.md.
//
// # Packages the tour links
//
// Packages lists them: the sqlite and postgres drivers, migrate and
// sqlkit, and play, the book's companion library for pictures and small
// games over std::canvas, each from its directory under lib/. Each is Nomi
// alone, so every runner, the browser's and a test binary's alike, runs it
// as it runs the block.
//
// The tour links each one's Nomi sources (packages_sources_gen.go, since
// go:embed reaches no file outside this Go package's directory). The files a
// package's `embed` declarations name (the sqlite driver's engine, a
// WebAssembly module) are in packages_sources_gen.go too, in base64
// (PackageEmbedded finds them as the front end resolves the patterns), and
// Source writes each as a `// FILE: <path> (base64)` section, so a binary
// file reaches the block's project byte for byte. `go generate
// ./internal/tourpackages` writes the file from the tree, and
// TestGeneratedFileIsCurrent (internal/tourpackages/tourpackagesgen) fails while it is
// stale. The postgres driver runs over std::net, which has no sockets in
// the browser, so there every call answers that Postgres cannot be
// reached.
//
// # How a block names one
//
// A block names a tour package as a project on disk names a package in a
// directory: its nomi.toml's [dependencies] has an entry whose dir is the
// package's directory under PackagesDir (Entry: `sqlite = { dir =
// "tour_packages/sqlite" }`), and the reader sees that tab. Source puts the
// package's files at that directory, with each tour package those name,
// and changes nothing the block holds, so the loader reads what the tabs
// show. A tour package's own nomi.toml names another by its directory
// beside it (sqlkit's `migrate = { dir = "../migrate" }`), as in this
// repository's lib/, so it reaches the same directory under PackagesDir.
// An entry from a directory of the block's own names the same place from
// there (`../tour_packages/play`), and an entry whose dir is anywhere else
// is a package of the block's own, which Source leaves alone.
//
// A block that imports a tour package and names no entry for it is an
// error, at the import, whose help gives the lines to add, in the browser
// and in the doctest alike. The one exception is the beginners' book
// (pages under tour/src/content/docs/book/, attachesUnnamed): a first
// chapter shows a program as the one file a beginner writes, so Source
// writes the entry out of sight, in the block's nomi.toml or in one it
// adds. The rule reads the page's path under the tour's docs, which the
// doctest passes from the page's file and the page's worker from its URL
// (nomiSetPage).
//
// TestTourWasmAnswersTheTourBlocks runs every block on the staged wasm
// under Node, held to its expect block; TestTourWasmRunsTheSqliteDriversTests
// runs the driver's own sqlite_test.nomi there, and cmd/nomi's TestLibModules
// runs it natively.
package tourpackages
