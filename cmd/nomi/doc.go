// Command nomi is the Nomi CLI: run, check, test, build, fmt, effects,
// the package commands, `nomi tool`, `nomi types`, `nomi editor`
// (internal/editors), `nomi upgrade` (upgrade_cmd.go), the language
// server, the debug adapter, the MCP server and, with no arguments, the
// REPL.
// docs/tooling.md documents its commands and flags for users. This comment
// says how `nomi build` and the REPL are put together; build.go,
// build_web.go, run_web.go, build_vm.go and repl_vm.go open with what each
// command does, and effects_cmd.go with what `nomi effects` prints and
// writes.
//
// # Commands
//
// main.go's commandTable lists every subcommand once: its name and
// aliases, its usage, whether it takes --offline and --all-calls, whether
// it may download modules, and what runs it. main finds the command there,
// answers `--help` or `-h` among the command's own words with its usage on
// stdout, takes the shared flags, and prints the error the command returns.
// `nomi help <command>` prints the same usage. For `run` and `tool` only
// the words before the program are the command's (command.programArgs).
// TestHelp_EveryCommandAnswersHelp asks every row for its usage.
//
// A program `nomi run` or `nomi build` takes is a file, or a module's
// directory whose nomi.toml lists one entry point (programEntry, over
// frontend.EntryFile, which `nomi check` resolves entries with).
//
// `run`, `check`, `build`, `test` and `effects` with no path act on the
// current directory. Each reads its path through pathOrHere, which gives
// `.` for none, so everything after is what the command does with a
// directory. `run` takes no path only when no word follows but nomi's own
// flags: its first word that is no flag is the path, and the words after
// it are the program's.
//
// A workspace's root (a directory with a nomi-workspace.toml) is no
// package. There `nomi check`, `test`, `fmt` and `effects` act on every
// member through the enumerations they share (frontend.WorkspaceFiles),
// `effects` one member at a time since each has its own tables; `run`,
// `build`, `tool`, `types`, `new`, `init` and the one-package edits of
// `add`, `remove` and `update` answer workspaceRootError, which lists the
// members. `nomi new` and `nomi init` under a root add the new package to
// its members (joinWorkspace).
//
// # nomi build
//
// `nomi build` writes one executable: the nomi-vm binary with the program's
// linked IR image appended (build.go). It is not native code; it skips the
// front end at startup. `--target <os>/<arch>` cross-compiles, and a
// js/wasm module gets wasm_exec.js and nomi-node.mjs (node/), which runs
// it under Node, beside it; so does a js/wasm `nomi build-vm`. The loader,
// and nomi.js for --web, pass the program's arguments and environment as
// the globals rt/jsprocess reads, so no fixed limit applies to them. What a runner
// does with the image, the runner variants without the network, the image's
// layout and embedded files, the WebAssembly forms, the wasip1 reactor,
// .nomic files and runners from a release are in the vmrunner package doc.
//
// `--web` writes a browser folder (build_web.go): the js/wasm module
// app.wasm, nomi.js (Go's wasm_exec.js wrapped in a function, then the
// loader, which starts itself as each run's module worker), nomi.d.ts with
// a typed `call` per exported function (internal/webtypes), the page, and
// the author's static files. A program that lists its locales embeds only
// `[i18n].web_embedded`'s, gets one locales/<tag>.nomil per other listed
// locale (fetched by Locale.load through nomi.js), and its image's phrase
// tables omit those locales' texts. nomi.js's load starts the worker in
// call mode, which runs one exported function at a time on the booted
// program. The page of a program that reaches the display class has a
// canvas, which nomi.js's run transfers to the worker for the runner to
// draw on (vmrunner's display_js.go, internal/stdcanvas's Browser).
//
// `nomi run --web` (run_web.go) serves the generated files from a
// temporary directory and the static files in place, on localhost. It polls
// both: a source change rebuilds, a static change only reloads. The reload
// script is added to each .html page as it is served, never written. A
// plain `nomi run` of a program that draws, which nothing here can show,
// loads it (vmcmd.Load), finds that CheckRun refuses it, and serves it as
// `--web --open` does (vm_cmd.go); NOMI_BROWSER names the command that
// opens the page, or `none`.
//
// # The Rust engine
//
// Under NOMI_ENGINE=rust, `nomi run` and `nomi test` load their programs as
// they do without it and hand the images to nomi-engine in the place of this
// process's VM (engine.go, internal/rustengine). `nomi build` appends its image
// to nomi-engine in the place of nomi-vm. What the engine has no part in is
// refused.
//
// # REPL
//
// `nomi` with no arguments keeps one live VM and links each input into it,
// lexically scoped across inputs as GHCi is. repl_vm.go's opening comment
// says what an input's file holds and how each kind of definition carries;
// this section says how the file is checked, lowered and linked.
//
// Each input is one file of the session's program, `repl_in<N>`, a key with
// no directory, so an `embed` pattern reads the working directory. The
// session has no project root, so `[i18n]` is its default: source locale
// `en`, no catalogs. lexer.IsComplete treats an input ending inside an open
// raw or triple-quoted string as one that continues.
//
// Checking. The file is checked against the earlier files' interfaces
// (vmhost.Session.CheckFile and LoadFile, vmhost/session_files.go). One
// analysis.ProgramInterfaces, made by analysis.NewStoredInterfaces over
// frontend.Checker.SessionSource, lives for the session and grows by
// AddFile; SetEntry makes each new file the entry while it is checked, and
// RemoveFile drops the file of a failed input. Each file's impl headers are
// resolved once, by its own check, and kept.
// frontend.Checker.CheckSessionFile reports the file's diagnostics as a
// from-source check reports the entry's; the reductions over every file's
// bodies are not rerun, since earlier files passed them. A session's
// program (analysis.SourceProgram.Session) differs from a project in what
// makes its files read to the user as one file: an inherent impl may
// extend a type another of its files declares, a `derive` may name one,
// lowered from that file's declaration (analysis.LowerDerivesWith,
// ImportedTypeDecl) with the derive as the impl's origin, and each file is
// inside every other for `private` and an opaque type's inside
// (analysis.FileDecls.Session), which the builder asks before it calls a
// private function or reads a private once of another file
// (irbuild's gen.sees). The declarations the session writes into a file
// (a value's host functions and once, a once's forcing function) are
// `private`, so a value of a private type crosses inputs. Each new file's
// boot application type joins earlier boots' (Session.Commit adds them to
// AppTypeNames).
//
// Boots. A `fn boot` runs with every input after the one that declares it.
// The machine keeps its boot when a new entry declares none
// (vm.Machine.Extend); a later file imports the boot's file whole, its
// `main` is checked as running under that boot
// (analysis.CheckAppRootsUnder, Session.SetBoot), and its lowering reads
// application fields as an entry with a boot does
// (irbuild.SessionObjects.Boots).
//
// Lowering. The file is lowered on its own (irbuild.LowerSessionFile)
// against the earlier files' modules, which the session keeps in memory
// (irbuild.SessionObjects) and the machine already links: every earlier
// file its check read is fromObjects, and the new file's names resolve to
// their symbols by linkage name, as irbuild.LowerFile resolves kept
// objects. An earlier file that declares anything generic is read with its
// bodies grafted onto its interface (ProgramInterfaces.SetBodies,
// analysis.GraftBodies) and checked, and its gen is linked rather than
// fromObjects, so it lowers the instances the new file needs that no
// earlier lowering made, into a module of its own. The registry's
// program-wide sets (instances held erased, enums boxed, refused
// synthesized impls) only grow: nothing before the new file is lowered
// again. The new modules are linked into the machine with vm.Machine.Extend
// and committed to the session's objects once the input ran
// (Session.Commit). TestIROnceSibling_ACallThroughAnImportedFunctionValuedOnce
// (internal/irbuild) and TestAGenericReceiversImplIsSeenWithoutItsFile
// (internal/analysis) hold two cases this shape exercises in every program:
// a call through a function-valued `once` imported by name, and the impl
// header of `impl Named for Box<T>` (a generic receiver with no `<T>`
// clause) being seen without importing its file.
//
// Positions. Every position the REPL shows is a line of the input the user
// typed, counted from its first line. An input is one declaration or
// statement, so its text sits in its file in one piece under the lines the
// session writes above it, at the columns it was typed at (a final
// expression's binding is a line of its own, and a once's initializer
// keeps its indent). The file's lowering takes those lines off every
// position it holds (vmhost.Session.LoadFile's linesAbove,
// irbuild.Module.LinesAbove, ir.Pos.Below), so a `dbg`, a `todo`, a failed
// assertion and a trap name the input's line, an earlier input's included,
// and the instances a later input asks of an earlier input's generic
// function too. A diagnostic's or a decline's position is a line of the
// file, which replSource.explain maps back through the same layout.
//
// Redefinitions. A redefined impl is taken out of its earlier file's text
// (Session.ReplaceFile, its lines blanked) before the input is checked, so
// no check sees two, and put back if the input fails. Once the input ran,
// each old impl function is redirected to the new one (Session.Supersede,
// vm.Machine.Redirect, matched by linkage name with the file key changed),
// so code earlier inputs compiled calls the new impl. An old function the
// new impl does not write, as a derived Equatable, Hashable, Debug or Display writes
// none, is redirected to the machine's function that answers it by the
// value's shape
// (vm.Machine.ByShape), which drops the type's hand-written body from the
// machine's per-type tables; a later impl that writes it takes it back.
// A value's or once's type is kept as source with each REPL-declared type spelled through its
// file (vmhost.Checked.LocalType's qualifier, analysis.TypeTextQualifying).
// When that spelling does not check, because a std type in it is one the
// input's names do not bring into scope (`calendar.Date` through a whole
// import, or the PositiveDuration a range gives `Duration.seconds(2)`),
// each std type is spelled through its module instead, which the files that
// keep and read the value import under an alias (replStdSpelling).
// A type with no Debug block renders by its shape, so code an earlier
// input compiled for it calls no Debug body. A later input's written
// `impl Debug` for the type still reaches that code: the live machine,
// which Extend has extended, renders a value no body of a rendering owns
// through the hand-written Debug impl it holds for the value's type
// (vm.Machine's debugImplHook, over the table an assertion's rows read),
// and a later derive or impl that replaces the written one is reached
// through the redirect. A derived Debug renders as the shape does. A
// machine no later lowering extended, as every machine outside a session
// is, renders as the builder said. The front end synthesizes a name-only
// Debug only for an opaque or host type, which a later input's written or
// derived one outranks (analysis.ImplPrecedence), and once the input ran
// its functions are redirected as a redefined impl's are. An impl in a
// third file (neither the type's nor the caller's) is found for a std generic
// instance by the type's declaration (irbuild's implForDecl), as
// `Json.encode_as(r)` needs for a later input's `derive ToJson for R`.
//
// Declarations and names. Every top-level declaration the parser makes is a
// declaration of the input's file, never a statement of its `main`
// (replDeclOf; TestReplVM_EveryTopLevelDeclarationIsADeclaration parses one
// of each node type). A `phrase` or `noun` (ast.KeywordDecl) and an `embed`
// share the key `value <name>` and are imported by name, as a type is; the
// front end expands each in the input's file. The name joins the input's
// function names, so it shadows an earlier function, once or value of that
// name, and a later function shadows it. A file imports only the names its
// text names, so the REPL hands the session every name in force
// (Session.SetScopeNames, SourceProgram.ScopeNames), and the entry's check
// offers them in a "did you mean" hint beside its own scope's
// (analysis.FileDecls.ScopeNames: a capitalized one as a type, through the
// registry's Names, any other as a value).
//
// Cost. TestReplVM_AnInputsCostDoesNotGrowWithTheSession counts what each
// input's checks build (top-level declarations of its file and the files
// they read) and its lowering makes (functions), from Session.Cost, and
// requires the hundredth input to cost what an early input of the same
// shape did. TestReplVM_WallTimePerInput prints wall time per input:
//
//	NOMI_REPL_TIMING=500 go test ./cmd/nomi -run TestReplVM_WallTimePerInput -v
//
// On an Apple M2 Max, for inputs that each declare a function and a value
// and call the first input's function, input 10 takes 2.4 ms, input 100
// 2.5 ms and input 500 2.9 ms (median of nine). The first input takes about
// 0.8 s, for the stdlib.
package main
