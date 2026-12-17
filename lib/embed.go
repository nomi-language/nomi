// Package lib carries the directories of the lib packages the tour links
// into the tour's wasm (cmd/nomi-wasm) and into every test that runs the
// tour's blocks, which give a block the files it imports from them
// (internal/tourpackages). It is a package of its own, outside internal/,
// only because `//go:embed` reads no file above the embedding package's
// directory; nothing outside this module imports it.
//
// This file belongs to the compiler's Go module, not to a lib package: it
// is in no package's directory, and the Nomi tools read no Go file.
package lib

import "embed"

// Files are the directories of play, the sqlite and postgres drivers,
// migrate, sqlkit and sqlitejobs, at the paths they have here, as
// `//go:embed` takes a directory: every file in it but one whose name
// starts with `.` or `_`.
// internal/tourpackages chooses from them the files a block is given.
//
//go:embed play sql/postgres sql/sqlite sql/migrate sql/sqlkit jobs/sqlite
var Files embed.FS
