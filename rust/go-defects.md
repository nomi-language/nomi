# Defects of the earlier engine

These are behaviors of an earlier engine of Nomi, written in Go ("the Go engine"
below), and of the Go libraries it used, that were wrong. An entry that says what
the Rust engine does instead is one that the Rust engine deliberately does not
copy. In every other the Rust code is wrong in the same way, since the recorded
output has that behavior, and the entry says what the right one is. The Go files
an entry names are in the repository's history alone.

Fix an entry together with the records that it moves, then delete it.

## HTTP (`nomi-host`)

- **A file's content crosses as a String.** `http/host.answer_content` answers a
  flat list of Strings with the body among them, so a file that is not UTF-8,
  such as a picture, is a String that no Nomi program should hold. The Go
  engine carries the octets anyway. The Rust engine has no such String and
  refuses it as unsupported. It should answer the body as `Bytes`, which
  changes the signature in `std/http/host.nomi`.
- **An error names a file of the compiler.** `Router.new` says of two patterns
  that conflict where each was registered: a path and a line of
  `internal/stdhttp` on the machine that built `nomi`. The Rust engine leaves
  that out, and is not to have it.
- **Which conflict `Router.new` names can change from run to run**, when a
  pattern of wildcards alone conflicts with several (`net/http` goes through a
  Go map). The Rust engine names the first registered.
- **A CONNECT with an empty part in its path** (`//a`) matches a wildcard that
  has no value for it. Go panics when it has fewer values than names, and
  gives the names each other's values when it does not. The Rust engine leaves
  out the names that have none. The part should match no wildcard.
- **A cookie with a great `Max-Age` may be over at once.** `cookiejar` counts
  its age in nanoseconds of 64 bits, which wrap around past 292 years. Such a
  cookie should be kept.
- **An error of a redirect names the first address.** When a redirect leads to
  a URL the client cannot use, or to a server it cannot reach, `InvalidUrl` and
  `Connect` name the URL the program asked for, beside the reason the other one
  failed. They should name the one that failed. `errorParts` in
  `internal/stdhttp/client.go` reads the program's request.
- **A form's part in quoted-printable** with a line of over 4096 bytes is
  refused with `bufio: buffer full`. A part without a name should be skipped,
  and when its quoted-printable is bad Go goes on reading from the middle of it.
- **What comes after a part that does not decode depends on how the form
  arrives.** `next_part` reads what is left of a part in `quoted-printable`
  through its decoder, which gives up at the first mistake. The rest of what
  had arrived by then is lost with it, and the next boundary is looked for
  after that. The part should be read to its end undecoded.
- **`Multipart` written to a `Writer` that fails goes on.** `writeParts`
  drops each error, so a write that fails between two that do not is an `Ok`
  with a piece missing. When the headers of a file fail, it writes to a part
  that is `nil`, and the program panics. (`nomi-host` answers the first
  error.)

- **A body that fails is sent as if it were whole.** When the function of a
  `Body.Produce` answers `Err`, `respond` in `std/http.nomi` drops that and
  ends the response, so the client has the last chunk and takes what came for
  all of it. The connection should end without it. The mistake is in std, so
  both engines have it.
- **The answer to a request can be lost at SIGTERM.** The process exits when the
  tasks of the program's scope have ended, which is before `net/http` has
  written what the last of them answered (`InstallShutdownSignals`,
  `rt/shutdown.go`). The Rust engine sends it (`sockets/server.rs` of
  `nomi-cli/tests`).
- **A cancel does not end a read of another task's connection.** Go closes a
  connection when the task that opened it is canceled (`connWith`,
  `internal/stdhttp/netconn.go`), so a canceled task that reads a connection
  its parent opened goes on, and so does the block that waits for it. The Rust
  engine ends the wait (`sockets/scheduling.rs`).
- **A client that was not told to go on holds up the server.** After a 417, or an
  answer to a request with `Expect: 100-continue` whose body no handler read,
  `net/http` waits for the body before it closes the connection. A client that
  waits for the end of the connection waits for good. The Rust engine closes it.
- **A WebSocket's function may end without being told of the client's end.** When
  the client ends its side of the connection soon after the handshake, the
  function that `accept` runs stops where it receives, and what comes after that
  never runs. The Rust engine answers the receive with `Closed` and 1006, as
  both do half a second later.

## Text (`nomi-text`, `nomi-host`)

- **Line breaking.** `String.wrap` can break between an emoji with a skin tone
  and a following full stop (uniseg rule LB30b returns state 1 where 0 is
  meant). The look-ahead of LB25 runs after any hyphen. A U+FFFD in the text
  ends the look-ahead.
- **Sentences and words.** No rule for a separator after the SB8a spaces. Ⓜ, 🅰,
  🅱, 🅾 and 🅿 sit in two overlapping rows of the word table.
- **Unicode version.** Grapheme clusters follow Unicode 15.0 (no rule GB9c),
  ported by hand from uniseg. The `unicode-segmentation` crate would replace
  the port.
- **NFC.** U+1099 U+110BA composes into U+1109A (x/text keys its table on the
  low 16 bits).
- **String literals.** Go's quoting panics on some invalid UTF-8 such as
  `"\xff\u200d"`; the Rust code escapes the joiner. A Nomi String should never
  hold that.
- **Strings that are not UTF-8.** `Url.parse` of the path `/%ff` answers one in
  Go. The Rust function refuses. Decide whether a String may hold such bytes.
- **A line of a message's body.** In quoted-printable text, a line feed is lost
  when only encoded characters are between it and a lone carriage return:
  `\ré\nb` puts `b` on the line of the `é`. Go's `mime/quotedprintable` keeps
  the carriage return in mind through them.

## Numbers (`nomi-num`)

- **Float math differs by processor in Go.** `exp`, `log`, `pow`, `hypot` and
  the trigonometric functions are ported from Go's source and give Go's arm64
  answers on every machine.
- **`exp`** returns 0 for x between about -745.13 and -744.79, where the
  nearest Float is 5e-324.
- **Decimal hashing.** Equal Decimals can hash differently, because
  normalizing never raises a negative scale to 0.
- **`String.to_float`** answers None for long exponents.

## Regular expressions (`nomi-regex`)

- `String.ends_with?` with a regex that leaves a `\Q` open (`\Qab`), or that is
  already as large or as deep as Go allows, panics. It compiles `(?:pattern)\z`,
  and that does not compile. The answer should be whether a match ends the text.
  Go panics with a nil pointer's text when asked again, and the Rust crate
  gives the first text each time.
- An unknown class name, as in `\p{Foo}` or `[[:foo:]]`, is reported as an
  `invalid character class range`.

## JSON, TOML, XML, HTML (`nomi-host`)

- **An Int past 64 bits in a `Dynamic`.** `Dynamic.inspect` writes it
  `<*big.Int>`, and an extractor of another type names its kind so. `as_float`
  refuses it, where it widens a smaller Int. In Go such a Dynamic does not
  equal itself, and two that are equal can hash apart; that part is not
  copied.
- `Dynamic.index` at the largest Int64 says `list with at least
  -9223372036854775808 elements`.
- `Json.decode("1 ]")` and `"1 }"` answer `Ok(1)`; `"1 ,"` is an error.
- A JSON error for a misplaced multi-byte character names its last byte, and
  its text depends on where the character falls in a 64-byte buffer.
- `Toml.decode` promises keys in the order written, but a table created only
  by a dotted key or dotted header comes last: `a.c = 1` then `b = 2` gives b
  before a.
- A TOML error's offset and column are too early when the text starts with a
  byte order mark.
- HTML unescaping: `&#x100000041;` gives `A`; `&#1` without a semicolon stays
  text but `&#12` is read.
- An XML mistake just after a line end is given column 0.

## Files (`nomi-host`)

- `fs.create_dir(path, parents: True)` of a path that is a file answers
  `NotADirectory` on the disk. The doc comment and the sandbox say
  `AlreadyExists`.
- `fs.rename` to a directory answers `AlreadyExists` on the disk, whatever is
  moved. The sandbox answers `IsADirectory` for a file and replaces an empty
  directory with another.
- `fs.list` names an entry that is not UTF-8 with one U+FFFD for a run of bad
  bytes, where its doc comment says one for each bad sequence.
- `fs.list` of a file answers `Other` with the code `EBADF` in a WASI module
  under wasmtime, where another system's answers `NotADirectory`. The host is
  what says it, and the file should be looked at first.
- `fs.set_times` keeps the low 64 bits of a time's nanoseconds, so one after
  the year 2262 becomes another time. It should be refused.
- A sandbox takes `b.txt/../new` when `b.txt` is a file or is missing, and
  makes a file no other path reaches. A listing then has `new` twice. The
  answer is `NotADirectory` or `NotFound`, as on the disk.
- `fs.rename` of a sandbox's `/` moves the root and leaves everything below it
  without one. Not copied: Rust answers `EINVAL`.
- A write or a `File.truncate` far past the end of a sandbox's file panics.
  Not copied: Rust answers `EFBIG`, as the disk does.
- `ReplaceAtomically` makes its temporary file in the directory that is left
  when `..` is taken out of the path's text, which is another one when a
  symlink comes before the `..`.

- Two errors of a path that leads out of a `Dir` on the disk are `Other` with
  the code `unknown`, where the doc comment of `Dir` says `InvalidPath`:
  `create_dir(path, parents: True)` of a symlink that leads out, and the close
  of a `ReplaceAtomically` write to `..`. Nothing outside is changed.
- A `ReplaceAtomically` writer that is closed after its `Dir` answers `Closed`,
  loses what was written and leaves its temporary file. The doc comment says a
  `Writer` outlives its `Dir`. Not copied: in Rust it does.

## Dates, times and zones (`nomi-host`, `nomi-zones`)

- Parsing accepts signs inside a field: `2024-+1-01` and `+1:02:03` parse.
- `DateTime.to_string` drops the seconds of an offset: New York before
  1883-11-18 is -4:56:02 and prints `-04:56`.
- Go reads the machine's zone database before its embedded copy, so zone names
  and pre-1970 offsets vary by machine. The Rust crate has only the embedded
  database, which is the intended behavior; the Go engine is the one to change.

## Locales (`nomi-locale`)

- Six scripts corrupt the tag (`Zmth`, `Zsye`, `Zsym`, `Zxxx`, `Zyyy`, `Zzzz`):
  `sv-Zmth` reads as `sw`, `pa-Zzzz` as `pa-Arab`.
- `en-000` is reported as an unknown subtag with empty text.
- Grandfathered tags match on the low byte of each character.
- A region override can be lost: `en-US-u-rg-uszzzz` becomes `en-US`.
- `Float.format` with a huge upper bound, `fraction: 0..=4000000000000000000`,
  ends the process with a Go panic, and a smaller one takes that much memory:
  the digits are padded to the bound before they are cut. The Rust crate pads
  nothing it cuts and answers `1.5`. A huge lower bound is a fault there.
- **A built program that parses its date fields in a lambda writes the wrong
  pattern.** A build leaves out the formats of a locale when every skeleton is a
  literal's. `SkeletonLiterals` (`internal/vm`) looks for a call of
  `DateFields.parse` in the functions with a name alone, so with the call in a
  lambda the image has no formats, and `yMMMEd` in French is
  `2026 janv. 5 lun.`. `nomi run` writes `lun. 5 janv. 2026`, and so does a
  program that the Rust command builds.

## Phrases (`nomi-phrase`)

- `useGrouping=always` groups only where `auto` does: 1234 in Spanish and
  Polish stays `1234`. It should be `1.234` in Spanish.
- A Go panic ends the process when `:number` or `:percent` writes a text that
  is not all digits, and it falls in a group or the locale has digits of its
  own: `+Inf`, and `NaN` as a percentage, in every locale; `NaN` in Egyptian
  Arabic; a literal past the largest Float, `{1e400 :number}`. Elsewhere a NaN
  is `NaN` and a negative infinity `-Inf`. A Float should be written as
  `Float.format` writes it, and the check should refuse the literal. The Rust
  crate has the same letters and does not panic: `+,Inf`.
- A noun's count written with a sign (`count=|+5|`) passes the check, and has
  the same panic. The Rust crate writes `+5`. The check should refuse it, as it
  refuses `{|+5| :integer}`.
- The reason for refusing `\u` in a catalog cuts the text after four bytes. For
  `"\u12é4"` that is in the middle of a character, and the text is not UTF-8.
  The Rust crate gives U+FFFD for the part left.
- A `\` before a character that is not ASCII is reported with the character's
  first byte: `"\é"` gives `\Ã`.
- A key that is no ordinal category is `not a ordinal category in English`. It
  should be `not an ordinal category`.
- **A program that lists no locales takes a catalog of any locale while it
  runs, and refuses some when built.** The Go image of such a program says that
  it lists every locale CLDR has, so a catalog for `xx` or `pl-PL` is refused as
  one `[i18n]` does not list. In `nomi run` its data says nothing of a list, and
  the catalog is taken. The Rust image is as Go's run, and takes it. Both should
  give one answer.

## Cryptography and compression (`nomi-crypto`)

- **A short preset dictionary at levels 7 to 9** can corrupt what
  `std::compress` writes as zlib or raw deflate. When the data does not
  compress, Go's `compress/flate` (1.27) puts the dictionary's bytes into the
  stream as well. Random data of 300 bytes after a dictionary of 10 decodes to
  310 bytes; a dictionary of 3000 bytes did no harm. A zlib reader reports a bad
  checksum, and a raw deflate reader answers the wrong data. The Rust crate does
  not copy it.
- **A stored bcrypt hash** is read loosely: what follows its 60th byte is
  ignored, a version below 2 is taken (`$1a$`), and a line break inside the salt
  is skipped. Each should be refused as not a bcrypt hash.
- **An RSA key of three or more primes** is accepted without checking that they
  multiply to its modulus. It should be refused where it is read. Go then signs
  with it, and the Rust crate reports a decryption error.

## WebAssembly (`nomi-wasm`, `nomi-host`)

- **A fault in an import that the module's start function calls is lost.** The
  program goes on with an `Err` that says the module cannot be instantiated,
  `an import failed (recovered by wazero)`. The fault should go on through
  `wasm.instantiate`, as it does through `Instance.call`.
- **A memory of 4 GiB says its size is 0** and refuses every read and write,
  since wazero has the size in 32 bits.
- **A module that ends in an empty custom section is refused**, with `failed to
  read custom section name[x]: EOF`. The section is valid.
- **Some of wazero's texts are wrong.** A module with a memory of its own
  beside an imported one is refused with `at most one table allowed in module`,
  and 4294967295 pages are called `3 Ti`. The text of a start function that
  fails can name the export of another function, since wazero counts the
  module's imports twice there.

## Test reports (`nomi-report`, `nomi-vm`)

- `assert holds?(even?, 3)` prints a useless row, `even? = <func: even?>`.
- An assertion's row for a named argument of `Struct.update` has the name in
  it, `updates: {n: 5}`, where the row of any other call has the value alone.
  (`nomi-build` leaves the name out.)
- **A piped call that names an argument past one left out shows its arguments,**
  where no other piped call does. `assert (xs |> Iter.sort_by(key: f)) == ys`
  has a row for `f`, since `namedPlacedCall` does not ask whether the call is
  piped, as `recordedQualCall` does. There should be no row. (`nomi-build` has
  none.)
- A `subtests` row whose helper runs its own `subtests` reports "2 of 2
  subtests failed" and none of the inner rows.
- **A test under `Clock.Virtual` that waits for a socket or a process at its time
  limit ends the run.** It `could not be stopped`, and no later test starts. It
  should be stopped as any other is, and the rest run. (`nomi-vm` does.)
- **The end of a `///` comment and of a raw string has no color** in a report or
  a diagnostic. The text of such a token is without its slashes or its quotes,
  and `NomiLineFor` colors as many bytes as that has. It should color the whole
  of it. (`nomi-syntax` does.)
- A test that fails an assertion, and whose boot cleanup also traps, prints
  only the assertion. (In the Go runner; check the Rust runner when fixing.)
- **`stdlib.expect` leaves out what a module's tests print to standard error**,
  such as the trap that the example of `Actor.send` causes on purpose. The Go
  harness gives the runner a writer for it, and `openTests` in
  `internal/vmcmd` drops that for a module of std, so the text goes to the
  test binary's own standard error. The Rust harness
  (`rust/nomi-cli/tests/expect`) leaves it out too. The records should have it.

## Programs that run programs (`nomi-compile`)

- **`compiler.run` indents only the first of its analysis errors.** The text is
  `analysis errors:`, the first error after two spaces, and each other one at
  the start of its line. All should be indented. (`compiler::image`)
- **`compiler.run` answers an `Err` for a program that ends with status 0.** A
  `main` that answers `Err(Exit{code: 0, message: "m"})` succeeds under `nomi
  run`, and `compiler.run` answers `Err("m")`, without what the program printed.
  It should answer the output. (`nomi_vm::run_for_another`)

## Syntax (`nomi-syntax`)

- **A character that is not ASCII, outside a string and a comment,** is one
  illegal token per byte, each shown as the Latin-1 character of that byte:
  `é` is `Ã` and `©`. It should be one token showing the character.
- **The end of a multi-line string inside `${...}`** is recorded at the last
  byte of its closing delimiter, where every other token's end is one past
  it.
- **The end of a one-line string inside `${...}`** is not recorded, so it is
  taken to be as far from the start as the string's value is long, without its
  quotes and escapes. What follows it in a literal around it is placed too far
  left: in `Html"<p>${Some(Html"<i>x</i>")}</p>"` the inner literal's
  `assemble` is at the `i` of `</i>`, and the error about `</b>` in
  `Html"<p>${"x"}</b>"` is two columns before it. `scan_token` should record
  the end of each string, as `scan` does for one outside a literal.
- **Two parse errors have no position:** `expected ')' after arguments` and
  `expected type annotation`, where the text ends too soon. `nomi check`
  prints them without a file or a line.
- **A literal as a parameter,** `fn f(1)`, gets its line as its column, so the
  error about it points at the wrong place.
- **A string where a name goes** is refused as a keyword when its value is
  one: the field `"fn": Int` answers that `fn` is a keyword. It should say
  that a field's name is not a string.

## The formatter (`nomi-format`)

- **Parentheses around a name before an `else`.** `(y) = x |> g() else ... end`
  over several lines is written as `y =`, the pipeline below it, and an `else`
  on its own line, which does not parse. The parentheses should stay, or the
  `else` should end the pipeline's line.
- **A comment after the `..` of a list in an assertion's left side.** In
  `assert Vector[.., a] // c` with a comment on the line after `..`, that comment
  moves below the assertion's first line, and the `==` after it starts a line,
  which does not parse.
- **The comments at the end of a group's `boot case`** are written twice, in the
  `case` and after its `end`, and each format adds one more of each.
- **Imports in the body of a type's or an `impl`'s function** are not gathered
  into a block or sorted, and neither are those under a `once`. Those in a
  top-level function are.
- **A comment that ends an arm's `begin` block moves to the next arm.** The
  format drops the `begin` and the `end`, which leaves the comment above the
  next arm, and the next format puts it at that arm's indentation. The block
  should stay when a comment ends it.
- **A second format changes some texts again.** An arm or an argument whose
  value the author broke over lines counts as one on several lines, even when it
  is then written on one. So a `case` gets each arm's value below its pattern,
  and the next format puts them beside it. The choice should be made from what
  is written.
- **Nested `if`s take time that doubles with each level:** 20 of them, one in
  the `then` of the next, take over a second, and 40 do not end. The Rust crate
  lays a document out once for each indentation and is not slow.

## The language server

`TestLSPExport` writes what the Go server answers. `nomi-lsp` and `nomi-complete` copy these:

- **An outline shows names no source has.** The detail of a function that takes
  a parameter apart, `fn sum((a, b): (Int, Int))`, is `(__destr_1_8: (Int, Int))`,
  and a phrase's result is `phrase$.Phrase`. It should show the pattern and
  `Phrase`.
- **A module below another in std completes with its path, `http/testing`.**
  Accepting it, or `http/testing.request`, writes that into the program, which
  is no name in Nomi, and it is offered with its import where the file has one.
  The path of an import after `std::` is completed as `std::http/testing` too.
  It should be `testing` after an import, and `http::testing` in a path.
- **The link of `std::http::testing` opens `std/testing.nomi`,** as does that of
  each `testing` module of std. `importLinkTarget`
  (`internal/lsp/document_link.go`) looks a module up by one segment of the
  path. It should look up the whole path, `http/testing`.

- **A catalog's completion names the wrong numbers for some plural keys.** The
  numbers beside a category are looked for up to 1000 and by the rules for
  counting. French `many`, which 1000000 is, says `fractions`, and so does the
  `two` of an English `select=ordinal`, which 2 is. `pluralExamples`
  (`internal/lsp/catalogs.go`) should look where the check of a `.match` does,
  by the rules that the selector chooses with.
- **An error that only the lowered program has hides its other places
  from some editors.** One that does not read `relatedInformation` gets the
  places of a checker's error as `note:` lines, and those of an `[effects]`
  error in the field that it does not read. They should be lines too.
  (`publishDiagnostics` in `internal/lsp/diagnostics.go` adds the lowering's
  errors after it folds the others.)

It answers these rightly, and `rust/nomi-lsp/tests/differs.txt` has the reasons
for which its answers differ from the export:

- **A change of a doc example leaves the comment.** "Convert from pipe" or
  "Pattern match on" in a `//!` line that needs several lines starts only the
  first with `//!`, and the rest is code in the middle of a declaration.
  (`nomi-lsp` does not offer it.)
- **The imports of a file with a `derive`, a `phrase` or a `noun` are not
  organized** when the first of them starts the file. `textpos.Offset` answers
  0 for a line past the end of the text, where what the compiler makes is, so
  such a declaration seems to stand among the imports.
- **"Fix all" imports a type that the file has already,** when an import, a type
  parameter or a constant of the file gives it another way, as `std::bool.Bool`
  beside `bool.Bool` in std. The next check calls the import unused.
- **"Fix all" and "Organize imports" delete an import that leads nowhere,** also
  one that is being typed.
- **A hint tells a function to call itself.** `NonEmptyMap.max_by` in std is
  `must Iter.max_by(m, key)`, and the hint and its fix say to call
  `NonEmptyMap.max_by` there, which would never end.
- **A change of the code sees names that are bound further down.** "Inline
  variable" is not offered when a name in the value is bound again later in the
  block, and a `todo` that is bound later makes the placeholder
  `todo "fill in"`. `old` in the value refuses it too.
- **The function that is generated for a call gives a `T` that no one
  declares,** where the place of the call takes any type.
- **An outline and a file's links hold what the compiler makes.** The `impl` of
  a derive, and the imports that a `phrase`, a `noun` or an `embed` stands for,
  are listed at lines past two billion. An editor has nowhere to go for them.
- **Some errors have an empty range:** a parse error where the text ends, or
  at a string, a comment or a line break, and a typed literal whose tag is not in
  scope. An editor underlines nothing, or one character of its own choice. The
  range should be the token's.
- **A completion offers a name that is bound further down** in the block,
  which does not exist at the cursor yet.
- **A pipe does not offer `ToJson.to_json` and `Localize.localize`** for a value
  whose type has them, where it offers `ToSql.to_sql` with its import.
- **A completion shows a type that is not known yet as `Map<_, _>` or
  `NonEmptyMap<?1, ?2>`,** where a later line of the program settles it.
- **A completion says less of a file that is not open.** A type has no
  signature, and a function has none of its `where` and its `-> Unit`:
  `fn same?<T>(a: T, b: T) -> Bool` should end with `where T: Equatable`.
- **A completion offers files of a package inside the package,** whose path no
  import takes: `listed_locales::main`, where `listed_locales/` has a
  `nomi.toml` of its own.
- **A completion offers no function of a module whose import starts with the
  package's own name.** After `import sqlite::internal::engine` in the package
  `sqlite` it has `engine` and not `engine.stop`: it looks for the module under
  `internal/engine` and takes the name for another's.
- **A completion offers `json$` and `html$`,** names that the compiler adds.
- **The literals offered for a type leave out those in the doc of the first
  function in its body.**
- **Accepting a completion may leave a `}` behind.** Where the file imports from
  a module with its names on lines of their own, `sqlkit.{` to `}`, the edit that
  adds to that import ends at the last name, and the text no longer parses.
  `statementBounds` (`internal/lsp/code_action.go`) looks for the `}` on the
  line of that name alone. It should end after the `}` on a later line too.
- **A completion says nothing of a variant whose enum the file does not name.**
  After `mode: .` it has `variant of RoundingMode` and no documentation. It
  should have what it has once the enum is imported.
- **The documentation of a completion leaves out the impls of a type** in a text
  that does not check, and names the `OptionFrom` that a rule gives a type in
  some files and not in others.
- **`compiler.format` is shown as something with effects.** Its row in
  `internal/stdlibbindings` says that it is pure, and the lists treat it so. The
  engine asks its own table first (`pureCrossing` in `internal/vm/evaluate.go`),
  where a server's functions have no mark.
- **An error that no line of a manifest has is said to be on its first,** in the
  open files that it stops: `nomi-workspace.toml:1: a workspace needs members`
  for a file with none. It should name the file alone.
- **An error where the text ends may be over the first word of the file,** as
  "expected type name after 'struct'" is. The parser gives it no place. It
  should be over the last word.
- **A `workspace/symbol` in a file that is not open has byte columns** where the
  protocol counts UTF-16 units, so a name after a character outside ASCII is
  placed too far right. The export's projects have every file open and do not
  show it.
- **Renaming a local also edits another file** of the project that has the same
  name at the same line and column. `matchesIdentity`
  (`internal/lsp/references.go`) takes a symbol with no file for one of any
  file. Renaming the local at 27:23 of
  `tests/04-scalars-and-text/interpolate_display_value_test.nomi` edits 27:23 of
  `ints_test.nomi`. References answer the same way. A local belongs to its own
  file.
- **A rename to a name that is taken is not refused,** and changes what the
  program means or stops it compiling. Renaming `announce` to `d` at 78:12 of
  `rust/nomi-cli/tests/fixtures/lowering/erased_operand_row.nomi` writes `d(d)` where `d` is
  the test's value. It should be refused with the place that has the name.
- **Renaming a parameter leaves the labels of its arguments.** After `size` in
  `fn area(size: Int)` is `side`, `area(size: 2)` names no parameter.
- **Renaming a punned label writes one name for two.** The value that
  `.Valid{addr:}` binds, renamed to `at`, makes `.Valid{at:}`, which names no
  field. It should be `.Valid{addr: at}`.
- **Renaming an interface writes over its `self`.** A `self` type in the
  interface is a reference to it, so `fn show(x: self)` becomes
  `fn show(x: Shown)`.
- **A rename takes `old`,** a word of the language in an update, and the path of
  an import that has an `as`. Both leave a program that does not compile.
- **A file's new name leaves some uses of the old one,** as the `shapes` of
  `shapes.Point{x: 1}`. When `sqlite.nomi` is renamed, two edits that overlap
  write the new name over the path `sqlite::jobs`, which is another file's.
- **Some of a type's uses with a dot in its name are placed one part late,** so
  a highlight of `Probe.Local` marks `Local) -> B`.
- **A hierarchy leaves out calls**: those in a parameter's default, those of a
  re-exported function, and `Display.to_string(e)`, where definition leads to
  the impl. A call by an alias is marked with the length of the function's own
  name, and a phrase calls functions at lines that no file has.
- **A hint names the wrong parameter.** `hintCall`
  (`internal/lsp/inlay_hints.go`) counts the arguments as written. After a pipe
  the first of them fills the second parameter and is shown the first one's
  name, and a parameter with a default that is left out moves the names after
  it. It should read where the checker placed each argument.
- **A called parameter is shown the names of the function that has it.** In
  `fn apply(f: fn(Int) -> Int, x: Int)` the call `f(x)` is written `f(f: x)`.
  A function's type names no parameter, so there should be no hint.
- **A parameter's name is written at the operator of its argument.** In
  `area(a + b)` it stands before the `+`. It should stand before `a`.
- **A hint repeats a type.** A binding written `n: Int = 1` is shown
  `n: Int: Int`. It should have none.
- **A hint shows a name that the compiler makes** for a parameter taken apart,
  `__destr_1_8:`. It should have none.
- **Some expressions have no hints:** those in a `concurrent` block, a range, a
  spread, a condition of a `case` with no value, a default and a nested
  function. The walk does not enter them. A call of a function that an
  interface gives a type, `Int.min(a, b)`, has none either.
- **A hint shows a type that is not worked out,** as `: Map<?1, ?2>`.
- **Some semantic tokens have the wrong length or the wrong kind.** One of no
  length is made for what the text does not write, and one for a name with a dot
  can be as long as another name. What `semanticTokens` does not find is
  colored as a variable. Some names after a dot, a parameter of a host function
  and a type parameter of a type have no token.
- **The site marks no effects in a block that names a package of the tour.**
  `blocks.reached` (`cmd/nomi-wasm/blocks.go`) reads the source without the
  package's files, so the block does not load. (`nomi-web` marks them.)
- **A request from `std::http` stops the site's worker.** `nomiRun` holds the
  worker until the program ends, so the `fetch` that the request waits for
  never answers, and Go ends with `all goroutines are asleep - deadlock!`.
  (`nomi-web` answers the request with an `Err`, a `Connect` whose reason
  says that a program in a browser has no sockets, and goes on.)
- **Inline values show `subtype literal`,** the name of the function that the
  compiler makes for a subtype's rule, and a type that a `case` names.

It copies these:

- **A file's new name leaves the imports inside a body.** `importEntries`
  (`internal/lsp/file_rename.go`) reads the imports at the top of a file alone.
- **Without a `nomi.toml` a project is one directory.** References and renames
  asked for in `api/http.nomi` leave out `main.nomi` above it, which imports it.
  A rename then stops that file compiling. The root should be the folder that
  the editor has open.

No crate has a place for the rest yet:

- **Signature help answers in a comment and in a string.** `findCallContext`
  looks back through the text for a `(` and the word before it. In the doc
  comment `The hour (0 to 23)` of `std/calendar.nomi` it shows the signature of
  `hour`. It should read the tokens, and answer in an example's code only.
- **"Pattern match" on a call that answers a `Bool` writes `.False(value)` and
  `.True(value)`.** Those variants hold nothing. The checker accepts them, as
  "The checker" below says.
- **Signature help finds a callee by its bare name.** It reads the word before
  the `(` and looks it up in the names of the file. A function of a module
  (`strings.join(`), of a type (`Bytes.to_list(`), a local and a field have no
  help, and a parameter list that a declaration writes is taken for a call of
  it. A name that hides another gets the wrong one. It counts the commas in
  the text, so one in a string moves the parameter, and so does a piped call,
  whose first argument is the piped value. (`nomi-hover` answers from the
  checked call.)
- **Signature help leaves out the type parameters of a host function:**
  `io.print(` shows `fn print(value: T) -> Unit`. (`nomi-hover` writes
  `fn print<T>(value: T) -> Unit`, as the hover does.)
- **A hover on the first function of a type's body shows the impl** that the
  parser makes of the type's functions, `Opens `Point` for type-qualified
  functions.`, since the two have one position. (`nomi-hover` shows the
  function.)
- **`noun` and `embed` have no hover, and `phrase` has one that starts after its
  second byte.** Before that it is the hover of the phrase's function.
  (`nomi-hover` shows the word's text on all of each.)
- **A variant that is named through a module has no hover** where the text gives
  it fields, as in `sql.Error.Database{code:}`. The brackets of its pattern say
  that it matches a `Error`, and not `Error.Database`. (`nomi-hover` shows the
  variant.)
- **The range of a hover on a literal argument is as long as its value's
  text.** On `0.0` it is one byte. (`nomi-hover` has the literal as written.)
- **A keyword shows its general text where its construct is not found:** the
  `fn` of some lambdas has the text of a declaration, and the `or` between two
  patterns that of the operator.
- **The words `phrase` and `noun` have no general text:** the hover of one shows
  the declaration, as that of its name does. `internal/hoverdoc` has a text for
  each, and the declaration's comes first. (`nomi-hover` shows it.)
- **The parameter of a phrase has the phrase's own texts** below it, since the
  parameter's symbol has the function for its node. (`nomi-hover` shows them on
  the phrase.)
- **A hover on the text of an `Html` literal can show `std::html`,** as
  `html$`, a name that the compiler adds and the file does not have.
- **A module of std has no link to its reference page** when a file of std
  imports it, as `bytes` beside `std/bytes.nomi`. `stdModuleName` wants the
  `std::` of the import. (`nomi-hover` links each module of std.)
- **The last part of a dotted type's name has the length of the whole.** In
  `Result<Uuid, Json.ShapeError>` the hover of `Json.ShapeError` is also on the
  five bytes after it, and in `Day.Hours(n)` it is on `n`.
- **The docs of a struct are missing from a literal of it** when the file does
  not name the struct, as `{x: 0, y: 0}` for a field of the type `Position`.
  `targetStruct` looks the name up in the file. (`nomi-hover` shows the doc.)
- **A hover shows names that the compiler makes.** A character that a function
  takes apart is `__destr_34_19: Codepoint`, a list that `option_from` takes is
  for `value: base(Pair)`, an empty vector that nothing gives a type is a
  `Vector<?5>`, and the text and slots of an `Html` literal show `assemble`,
  `slot_text` and the other functions of `std::html` that write it.
  (`nomi-hover` shows the pattern `Codepoint(n)` and the type `List<Int>`, and
  no function of a literal.)
- **`self` in the import of a doc example shows the text of the word,** and not
  the module, which it does outside an example.
- **A name that a module takes from another shows the import,** `import leaf`,
  where it is a function or a type of `leaf`. (`nomi-hover` shows that.)
- **A type parameter with its bound in a `where` clause says that it has no
  bounds:** the `T` of `impl Show for List<T> where T: Show` where the impl
  names it, and the `K` of an interface's function. In the body of the impl it
  has them. (`nomi-hover` has the bounds in each place.)
- **A type parameter inside another type is written by its name,** in a hover
  that writes `_` for it alone: the fields of a `Held<T>` are `state: _` and
  `waiting: Vector<Waiter<T>>`.
- **What a constructor takes is said to be of the type it makes.** The list of
  `Pair([5, 6])` is "a `Pair`, from argument 1 of `Pair`". It is a `List<Int>`.
- **A variant that holds a tuple is `Tree.Node((Tree, Int, Tree))`** where a
  pattern names it, and `Tree.Node(Tree, Int, Tree)` in its enum. A payload that
  the enum writes as `io.Error` or by an alias loses that name there too. A
  variant that is named through an alias shows the alias. (`nomi-hover` writes
  each as the enum does.)
- **A parameter of a `host fn` has no signature below it,** as another
  function's has.
- **A `break` does not say which callback it leaves** in some callbacks of
  `Iter.loop` and `Iter.reduce`.
- **A field shows the doc of another struct's field.** `Ran.value` of
  `std/http/testing.nomi` has no doc, and its hover in another file has the one
  that `Ran.value` of `std/fs/testing.nomi` has. `info.content_type` of
  `std::storage` has a doc, and its hover shows none.
- **A subtype with no rule of its own says that its rule is an empty one:**
  "checked as a UserId when the program is compiled: ``", where `UserId` is over
  `PositiveInt`. (`nomi-hover` shows the type whose rule checks the literal.)
- **A function that an impl has says so in some calls alone.** `Int.remainder`
  has "*impl* `Remainder.remainder`" below it in a lambda whose parameter has no
  type yet, and nothing in most other calls.
- **The bounds of a type parameter are written twice** in the body of a function
  of std: `<T: Comparable and Comparable and Steppable<S>>`.
- **`if … then return` shows the text of the word** and not of the construct
  around it, and so do a `return` in it and the `fn` of a lambda that is an
  argument of a call in a struct's field.
- **`level: Level) -> Bool` in `std/log.nomi` shows the variant `Value.Bool`** on
  `Bool`, which the file has by the same name.
- **A hover's cost grows with the square of the file.** `hoverdoc.SyntaxAt` walks
  the whole file, and for each lambda a call is given `TokenAt` looks at every
  token. A hover in `std/calendar.nomi`, of 112 KB, takes about 40 ms.
- **Inline values change from one request to the next.** A name is shown once on
  a line, and `inlineValues` takes the first of its places there that a Go map
  gives. It should be the leftmost. The export has the line alone.
- **`nomi effects --why` changes from one run to the next,** and so does the
  hover on an effect in a `nomi.toml`. Twelve runs of `nomi effects --why
  std::actors lib/sql/sqlite` printed six answers: the calls are the same, and
  the way to one is another each time. It should be the same way each time.
  The cause is `inOrder` (`internal/vm/reach.go`), which lists the reached
  functions from a Go map and sorts them by position and then name with a sort
  that is not stable. The instances of one generic function
  (`taking_turn<T>` in `sqlite.nomi`) have the same of both, so they come in
  any order, and `Reach.Why` keeps the first one's way to the call. The help of
  a refused call changes in the same way. `nomi-effects` puts equal ones in the
  order that the walk reached them, and its export has every way to such a call.
- **Two dependencies' calls can count as one.** A report calls a file outside
  the project by its name alone, and `NotAllowed` and `Why` take a call once per
  name, line, column and effect. So the calls at `lib.nomi:3:5` of two packages
  are reported as the first. They should be told apart by the whole path.
  (`Charged::key`)
- **`nomi effects --tree` counts a `boot` and its failure as tests.** A file that
  tests boot from is headed `background.nomi: 2 tests`, though it has no test.
  It should name the boot without a count.
- **An effect of a `noun` or a phrase is reported at line 1073889280.** The
  checker makes a call for the declaration, at a line that no file has, and the
  refusal of `std::phrase` is printed there. It should be at the declaration.
  `nomi-build` gives such a call no better place: it is at the file's start.
- **The refusal of `lib::file.func(...)` points inside the call.** `nodeStart`
  (`vmhost/effects.go`) has no arm for a file that is named by its path, so the
  error is at the `.` before the function's name. It should be at the start, as
  for `file.func(...)`. (`leftmost` in `nomi_compile::effects`)
- **A program's errors leave some out without a word.** When a call is refused,
  `EffectError.Shown` gives the calls alone, and not the public functions whose
  effects are not known, which `nomi check` gives once the calls are fixed. It
  should give both. (`Refused::shown`)

## The checker

- Two calls of `Startup.new`, or of an entry's boot, outside test code are
  reported in a random order, since `checkAppRootsWith` walks a Go map. They
  should be in the order of the text.
- **A `Debug` the checker writes for a generic type loses its bound** in a file
  that does not import `Debug`. `std/actors` is one: `Actor<T>` gets
  `impl Debug for Actor<T>` with a plain `T`, where the same type in a file
  that imports `Debug` gets `T: Debug`. `buildTypeParamsWithFA` looks the
  bound's name up in the file and leaves out one it does not find. The bound
  should not depend on the file's imports. (`nomi-check` copies it.)
- **The name that an import lacks is said to be near one that the import
  cannot name.** Go looks among every name in scope in the file, so `import
  std::duration.{Nope}` answers "did you mean 'None'?", which the prelude has,
  and a program is offered the name of a module that the file imports. The
  names should be those that the file declares. (`nomi-check` copies it.)
- **Of the types on a cycle, only one has the error.** For `type A B end` and
  `type B A end` it is `B`, the later. For aliases each one on the cycle has
  it. The two should agree. (`nomi-check` copies it.)
- **A type that nothing has decided is shown as `_`** in one message and as
  `?` or `?1` in another, by where the message is made. One spelling should do.
- **A default of an interface whose value is of another type than it returns**
  is reported at the default's name, where `returnMismatchError` reports a
  function's at the value. It should be at the value there too. (`nomi-check`
  has it at the value.)
- **`'X' is a interface`** should say "an interface". (`nomi-check` copies it.)
- **The named arguments of a call whose callee is unknown** are never checked,
  where its positional ones are, so an error in one shows only once the callee
  is right. (`nomi-check` copies it.)
- **A map pattern after a type's name,** `Kvs{"a" => v}`, over a value of an
  unknown type says `got %!s(<nil>)`. Nothing should be said there.
  (`nomi-check` says nothing.)
- **A call's solution is written over the types inside its arguments.** After
  a generic call is solved, `checkGenericCall` replaces its type parameters in
  every type recorded below it. An argument that calls another function with
  parameters of the same declaration has those replaced too, so its recorded
  type is not its own. About 60 rows of std have this. (`nomi-check` keeps the
  right type.)
- **The text `rigid type parameter`** is in some recorded types of std's
  `lists`, `sessions` and `http/testing`: the stand-in that `unifiesAsResult`
  makes for a type parameter is never taken out again. (`nomi-check` keeps the
  right type.)
- **A literal that a parameter's pattern holds,** as in `fn (a, "x") -> a`, is
  reported at column 0 of its line, since `patternColOf` has no case for it. It
  should be reported where the literal is. (`nomi-check` copies it.)
- **Some names have no entry for the editor:** a prelude name in an
  annotation, a type parameter of a `subtype`, and a parameter of a `host fn`
  in a type. So hover and rename miss them. (`nomi-check` has them.)
- **A field is found by its struct's name alone** when the editor asks where
  it is, so 54 uses in std lead to a struct of that name in another file.
  (`nomi-check` leads to the field.)
- **A type with the name of one of the file's variants** leads the editor to the
  variant: `Bool` in `std/log.nomi` does. (`nomi-check` leads to the type.)
- **Coherence knows a host type by its name alone,** so a program's own
  `host type Handle` is a duplicate impl of `Debug` with `Handle` of
  `std/http/host`, once the program imports `std::http`. A host type should be
  known by its file too, as every other type is. (`nomi-check` copies it.)
- **Coherence compares a program with each module of std that the process has
  built,** so `nomi check` of a directory refuses `host type Handle` when
  another program there, checked before, imports `std::http`, and accepts the
  file on its own. A program should be compared with the modules of std that it
  reaches. (`nomi-check` compares it with those.)
- **An impl for a name that nothing declares is an orphan of std's** when some
  module of std declares a type of that name: `impl Debug for Money` without
  the import. The error that `Money` is unknown should stand alone.
  (`nomi-check` copies it.)
- **The place of a `try`'s operand is recorded as `Result<T, Int>`,** whatever
  the error's type is and where the operand is an `Option`. It should be what
  the `try` takes there. (`nomi-check` records that.)
- **An argument's place keeps the type its parameter had** before a later
  argument widened the call, and the conversion that the wider type needs has
  no record. Both should follow from the call as it ends. (`nomi-check`
  records them.)
- **A site has no type argument that only a call's result decides,** as in
  `Json.decode_as` and `Buffer.new`, so its reader works it out from the
  call's type. (`nomi-check` records it.)
- **A type's function that several impls of one interface have,** as
  `String.contains?`, is always the first impl's when it is used as a value.
  The type asked for should choose.
- **`Id(n)`, for a `type` without a rule over a subtype,** refuses a number
  whose range proves the subtype's rule, where the subtype's own call form
  takes it. The two should agree.
- **`dbg x` of a type parameter has no `InferredTypeParamBounds`,** though it
  asks for `Debug`. (`nomi-check` records it.)
- **The slot of an Html literal in a doc comment's test** is recorded one
  column early. (`nomi-check` has its own column.)
- **`checkAppRoots` leaves out some roots.** It passes over the tests attached
  to a function in a type's body, a function given to a named argument, and
  one that a pipe leads to, `x |> f` or `x |> tap f`. An app field read only
  there has no error.
- **A repeated key of a map literal is not reported** when the map's keys are a
  `Byte` or a subtype.
- **An operator that a `Map` or a `List` lacks** gets the hint to write an
  `impl Subtract<Rhs, Out> for Map`, which a program may not write, since std
  declares both. It should say that only std can. (`nomi-check` copies it.)
- **A `_` given to a function without type parameters** is not told the type it
  stands for, as one given to a generic function is. Both should be.
  (`nomi-check` copies it.)
- **"A type parameter is a type's name" is said of a function's parameters
  only.** A type's own, as in `type Box<Int>`, have the same mistake and should
  have the hint. (`nomi-check` copies it.)
- **`cannot unify String with Int`** is the error of a `type` over a tuple
  whose value has another part, where a `type` over anything else says what it
  wraps. It should say so for a tuple. (`nomi-check` copies it.)
- **The `Debug` the checker writes for a program's own `host type Int`,** or
  one with the name of another of the prelude's types, such as `List`, is
  reported as an orphan, since the orphan rule looks a host type up by its
  name. Nothing should be said. (`nomi-check` copies it.)
- **An error of a `concurrent` block, of a variant's pattern in a set pattern
  and of a reader left open by a `return` has a line and no column,** so its
  mark is at the start of the line. The block is one whose value is not used,
  and the `return` one of a variant called `Err` of the program's own enum. Each
  has a place. (`nomi-check` marks it.)
- **`h: Handler = if c then page else note` is refused** where `Handler` is
  `(Int) -> Reply` and the two functions give a `Page` and a `Note`, which
  implement `Reply`. The branches join as the type that is written, since each
  converts to it. So Go's error for `h = if c then page else note` has no help
  either, though the annotation is what it needs. (`nomi-check` takes the first
  and has the help.)
- **`Struct.update(5, 5)` is reported at column 1** of its line. It should be
  reported at the argument. (`nomi-check` copies it.)
- **An unknown type in a file, `config.Config`, is underlined at `config`
  only,** and at the whole name when it has type arguments. All of it should be.
  (`nomi-check` copies it.)
- **What is inside a literal is not checked when an import did not find its
  type.** After a failed `import shapes.Box`, `Box{n: "a" + 1}` has no error but
  the import's. (`nomi-check` copies it.)
- **An argument that is no `Iter`** is reported at the `.` or the `(` inside
  it, when it is a field or a call, and not where it starts. (`nomi-check`
  copies it.)
- **A type parameter that nothing has decided is shown as `?1`,** as in
  `Result<Int, ?1>`. (`nomi-check` shows `_`.)
- **A derived `FromJson` of a struct says twice that a field has none**, once
  at the field and once at the struct's name, as an unmet `where T: FromJson`
  of the function that reads it. An enum and a `type` say it once. `nomi-check`
  copies it (`read_as` in `body/demand.rs`). The field's own error should be
  the only one.
- **An impl function whose return type nothing declares is said to return
  Unit**, after the error that its type is unknown. The one error is enough.
  (`conforming_function` in `nomi-check`'s `body/conform.rs`.)
- **An unknown name in the `where` of a type with a rule is said twice**, once
  more at the type's name, where the checker writes its `option_from`.
  (`said_again` in `nomi-check`'s `declare/mod.rs`.)
- **An impl for `List<String>` answers for a `List<Display>`.** With
  `impl Shown for List<String>`, `Shown.shown(l)` of an `l: List<Display>` and a
  call that asks `where T: Shown` of it are accepted, and the engine then says
  that the call is not supported yet. Both should be refused. `nomi-check`
  copies it (`Mode::Same` in `Infer::answers`).
- **A path below a directory of std is said to have no directory.** After
  `import std`, `std::html::nosuch.x()` is refused with "there is no directory
  std/html/", which std has. Go lists no directory of std's when it writes
  this error (`reachError`, `internal/analysis/file_paths.go`). The error
  should say that `std::html` has no `nosuch.nomi`.
- **A pattern of a `Bool` takes a value its variants do not hold.**
  `case ready? .True(value) -> value` is accepted, and `value` is the `Bool`
  itself. For a variant of any other enum that holds nothing the message is
  "variant A carries no data; use the bare pattern A", and it should be here
  too.
- **An internal type is re-exported by a `self`.** `pub import engine.Tight.{self}`
  of a `Tight` without `pub` has no error, where `pub import engine.{Tight}` is
  refused: `reexport-not-public` looks at the names in the braces only. A `self`
  after a type is re-exported as any item is, so it should be refused too.
  (`nomi-check` copies it.)
- **A file may import a name that another file only imports.** Where
  `facade.nomi` has `import engine.{fast}`, `import facade.{fast}` is accepted.
  An import binds its names in its own file, so it should be refused as a name
  that `facade.nomi` does not have. Where the importing file is not the entry
  and its name sorts before `facade`, it is refused so, since a program's files
  bind their imports in the order of their names. A `pub import` of such a name
  is refused as `reexport-not-public`. (`nomi-check` copies all of it.)
- **`_ =` is what the error of an unread `Task.map` calls every binding,** and
  `_unread = xs |> Task.map(f, max_running: 2)` has it too. It should name the
  binding that is there. (`nomi-check` copies it.)

- **A type has the functions of the std impls that something has loaded.**
  `Int.from_missing()` and `Int.to_json(3)` are "type 'Int' has no member" in
  a program where nothing imports `std::json`, and are taken when any of its
  files does, or when `nomi check` is given another program that does. The
  interfaces that a type has should not depend on that. (`nomi-check` knows
  every impl of std, and takes both.)
- **A derive says that an impl is missing for a type that is not known.** With
  `m: Map<Key, Int>` in a struct with `derive ToJson`, where nothing is called
  `Key`, there is "no impl of `ToJson` for `Map<Key, Int>`" beside "unknown
  type". The second is enough. (`nomi-check` says only that.)
- **A refused import under the name `Struct` is still std's `Struct`.** With
  `shapes.{Patcher as Struct}`, where there is no `shapes`, the patch of
  `Struct.update(o, {inner: {.., a: 9}})` is read as one of std's function, so
  nothing is said of its bare `..`. Under any other name it is an error, as in
  each call of a function that is not known. (`nomi-check` says it under every
  name.)

- **The note of an iterator that never ends points at the start of the pipe.**
  With `_ = Range.from(1) |> Range.step_by(2) |> Iter.to_list()` it says
  "`Range.step_by` never ends" and has the place of `Range.from`. It should have
  the place of the function that it names. (`nomi-check` has that.)
- **A refused call form in a `dbg` statement is said at column 1.** `dbg
  lib.Span({low: 3, high: 1})`, of an opaque type with a rule, has the place of
  the statement, where any other form of it has that of `Span`. (`nomi-check`
  has that of `Span`.)
- **An error has a note that points at itself.** `"${Box{value: Feet{n: 0}}}"`,
  where `Feet` lacks `Display`, is "required to interpolate it" and then "also
  required here to interpolate it", both at the one place. The note says
  nothing. (`nomi-check` leaves it out.)
- **A bad literal in a generic function is said after those of the functions
  below it.** Errors of one file should be in the order of its text.
  (`nomi-compile` has them so.)
- **A type that nothing says is written in four ways.** The operand of `m is
  Some(_) or None` is an `Option<?1>`, `fn x -> x` where a `Unit` is asked for
  is a `(?) -> Unit`, a generic subtype is a `Held<T>` with the `T` of its
  declaration, and other errors have `_`. It should be `_`, which is what a
  program writes for one. (`nomi-check` has `_`.)
- **A slot of a typed literal that is a call is said at its parenthesis.** In
  `Sql"${Some(f)}"`, where the value does not implement `ToSql`, the place is
  that of the `(`. It should be where the value starts, as it is for an
  argument. (`nomi-check` copies it, in `slot_takes`.)
- **A missing name is said to be near one that its own binding defines.** In
  `x = f(1)`, where there is no `f`, the help is "did you mean 'x'?", but `x`
  is not in scope on its own right side. (`nomi-check` leaves the binding's
  names out.)
- **A local type with the name of one of std's lacks an impl in other words.**
  With a `Date` declared in a body, `Iter.max(...)` over it says "no impl of
  `Comparable` for `main.Date` (required by a `where` bound)" at the `(`. For
  any other type it says "does not implement Comparable (required by `where T:
  Comparable`)" at the function's name. (`nomi-check` says the second for
  each.)
- **A lambda's parameter is not in scope in a positional literal.** `fn x ->
  Student{x.first, x.second}` says that `x` is never read and that `x` is
  undefined, beside the error of the literal. (`nomi-check` says only the
  last.)
- **The bound that a help adds is written without its module.** In a function
  with `where T: Show`, a call of `b.Show.render` on a `T` is told to write
  `where T: Show and Show`, which asks for one interface twice. It should be
  `where T: Show and b.Show`. (`nomi-check` writes that.)
- **`x = List` has the help of an opaque type.** It says that `List is opaque
  outside its file: build one with a function that file exports`, where a
  program writes `[1, 2]`. `Vector` and `Map` have the same. (`nomi-check`
  gives no help there.)
- **`Vector.map(v, f)` is not told that `map` is an `Iter` function.** `List.map`
  and `Set.map` are, and `Vector.map` has `did you mean 'max'?`, since the help
  asks for a type that is a list or a set. (`nomi-check` says it of a vector
  too.)
- **A hole for a type parameter lists every name as one that fits.** The help
  of `Some(_)` says that the hole stands for a value of type `T` and that `add`,
  a function, and `A`, a variant of another enum, are in scope with that type.
  (`nomi-check` lists none.)
- **An imported variant that nothing names is not said to be unused** where
  another variant of its enum is written by its short form. With `import
  shapes` and `import shapes.Shape.{Ring}`, a `.Dot(n)` in a pattern hides that
  `Ring` is unused. With `{Ring, Dot}` in the braces Go says it.

## Tasks (`nomi-vm`)

- **A deadlock's report names the wrong wait.** The first report ends the
  `concurrent` block, whose end then waits for good too, and the second report
  replaces the first. So it says that `main` waits for its block, and not
  which `Task.await` stood still.
- **A cancel does not end the wait for a `once`** that another task computes.
  A task canceled there goes on when the value is there.
- **Awaiting a canceled task in a test** fails with a text that says `main`
  awaited it.
- **A call to an actor can go unanswered.** When the function that the actor
  runs for the call awaits a canceled task, `Slot.run` answers `Canceled`, and
  std's `kept_on_trap` takes that for a caller that left. The actor goes on, and
  the caller waits for good. It should be refused. The mistake is in
  `std/actors.nomi`, so both engines have it.
- **What `main` fails with after a SIGINT or SIGTERM is lost.** `main` goes on
  while the signal's drain waits for tasks. `entry` in `internal/vm/main.go`
  keeps a failure of its as the exit's message, but the goroutine of
  `InstallShutdownSignals` exits before that is printed. The message should be
  printed, with the signal's status.
- **A virtual clock stands still while a read waits for another task's read** of
  the same `Reader`, and a write for another's of the same `Writer`. When the
  first is of a function that sleeps, the sleep never ends, and a test runs into
  its time limit. The clock should go on, since what the second waits for is in
  the program. (`nomi-host` does the same, in `ask.rs`.)

## Lowering

- **A generic function of std called by its module evaluates its arguments
  twice.** `io.capture(input(), run)` calls `input` two times, so what it prints
  is printed twice. `qualCallLowered` lowers the arguments, and
  `stdGenericFileCall` lowers them again and uses the second values. A call of
  the imported name, `capture(input(), run)`, evaluates them once, as any call
  should. (`nomi-build` evaluates them once.)
- **A report shows an argument written as a percent, or with a minus sign,
  only when it is the last.** `assert eased(25%, at)` leaves out `25% = 0.25`,
  and `assert Drift.eased(at, 25%)` has it. The machine takes one for a literal
  by the instruction that made it, and the Go builder copies the last argument
  of some calls. Both should be shown, or neither. (`nomi-build` copies it, in
  `record_arguments`.)
- **A report leaves out the arguments of some std calls.** When an assertion
  calls a function of std and leaves out a default before an argument it gives,
  the report shows none of the arguments. The same call of a program's own
  function shows them all, as both should. (`nomi-build` copies it, in `call`.)
- **Some last calls keep the frame of the function that makes them.** A call
  that a function answers the answer of gives back the function's frame first,
  so that a function can go on by calling itself for as long as it likes.
  `MarkTailCalls` does not look inside a `concurrent` block, what `assert` and
  `testing.check` are given, the value of a `break`, a tagged text, the
  condition of an arm, a test in a comment, or an interface's default, so a
  function written in one keeps every frame, and one that calls itself there
  can run out of stack. All of them should give it back.
  (`nomi-build` copies it, in `last_calls`.)
- **A report shows the code an `Html` literal stands for.** For
  `assert Html.to_string(Html"<p>${wide}</p>") == "x"` the values hold
  `["<p>", html$.slot_text(wide), "</p>"]`, a list the checker wrote and no one
  else has seen. The value of the hole and of the literal are enough.
  (`nomi-build` leaves the list out.)
- **A function of a type is refused when it takes an `Iter` and has a default.**
  With `fn sum(xs: Iter<Int>, times: Int, count: Int = Iter.count(xs))` in
  `Bag`, `Bag.sum([1, 2, 3], 2)` is "not supported yet". The list is given to
  the default's function as a List, where it takes an `Iter`. The call should
  run. (`nomi-build` makes the list an `Iter` first, and runs it.)
- **The effects of a call with type parameters of its own are missed.** With
  `fn convert<A>(by: self, value: A) -> A` in `Convert`, a public
  `fn converted<T>(by: T) -> Int where T: Convert` that calls
  `Convert.convert(by, 1)` "has no effects", whatever the implementations do.
  The call names `convert` at `Int`, and the walk knows each implementation by
  the types something calls it at, which is none. It should count each
  implementation, or say that the effects are not determined. (`nomi-build`
  copies it, in `dispatched`.)

- **`nomi check` does not end on impls that grow through a List and a Map.**
  With `impl Up for List<T>`, whose function calls `Up.up({"a" => b}, n - 1)`,
  and `impl Up for Map<K, T>`, whose function calls `Up.up([w], n - 1)`, each
  asks for the other at a larger type. The limit on how large a type may be
  (`typeInstSizeCap`) holds for a program's own types and for no List or Map.
  It should refuse the program, as it does when both are structs of the
  program. (`nomi-build` limits every type, and refuses it.)
- **An `Iter` shows the fields that its source's `Debug` hides.** With
  `opaque struct Walk` in `lib.nomi`, `impl Iter for Walk` and
  `fn walk(n: Int) -> Iter<Int>` that answers a `Walk`, `dbg lib.walk(3)` of
  another file prints `Walk{n: 3}`, and an `impl Debug for Walk` is not called.
  `dbg Task.map([1], f)` prints the fields of std's opaque `Spawned`. The
  builder looks for the `Debug` of a source among the impls of the file it
  lowers, and the machine shows a source without one by its shape. An `Iter`
  that holds a source inspects as the source does (spec §12 *Display and
  Debug*), which for an opaque type is `<opaque Walk>`. (`nomi-build` finds the
  impl of each source, in `part_impls`.)
- **A `break` or a `continue` outside a loop is an internal compiler error when
  it is the last statement of its function.** `fn stop() -> Int` with the body
  `break 0`, which nothing calls, is refused with `lowerNode reached with
  *ast.Break, which is no expression`. It should have the error that the same
  function has with a statement after the `break`: that no callback of an
  iteration can catch it. (`nomi-check` gives that error at the keyword.)

## The debug adapter (`nomi-dap`)

- **A relative `cwd` of a launch is applied twice** when `program` is relative
  too. The adapter moves to `cwd`, adds it to the program's path and resolves
  that from where it is, so `"cwd": "app", "program": "main.nomi"` looks for
  `app/app/main.nomi`. It should look for `app/main.nomi`. (`launch::file_of`)

## Projects (`nomi-project`)

- **A value where `nomi.toml` takes a table of free keys is read as nothing.**
  `dependencies = "x"` is a package with no dependencies, and `modules = 3` in
  `[effects.self]` holds no module to anything, both without an error. The Go
  TOML decoder answers no error for a map that is given another type. Each
  should be refused at its line, as `package = "x"` is. (`Walk::value`)
- **A table's name that nothing closes is said at the line below it.** With
  `[module` on the first line, `nomi.toml` is refused at line 2, where the `]`
  is missing from line 1. (`nomi-project` says line 1.)
- **`nomi fetch` does not see that a file in the package cache changed.** It
  holds the cache's list of a repository's sums to `nomi.lock`, and never the
  files to the list, so it succeeds with a source file edited, removed or added
  there. It should hold the files to the list, or the guide should say that it
  does not. (`cache::look`)
- **A list of sums that is damaged is not fetched again.** When a repository's
  `+files` in the cache is empty, `nomi fetch` says "SECURITY ERROR", and when
  it has another text, that a line is no sum. Both stay until
  `nomi cache clean packages`. A list that is missing is fetched again, and
  these should be too. (`cache::look`)
- **`nomi outdated` of a release lists the compiler's own repository.** A
  release takes the first-party libraries at its version, and `nomi update` and
  `nomi add` leave them there, so the later release it names cannot be taken.
  It should be left out. (`edit::outdated`)
- **`nomi update` with no `nomi.lock` calls a project's own entry added.** It
  prints `<package> v1.0.0 (added: an updated package requires it)` for a
  package that `nomi.toml` names, since the lock did not have it. Only one that
  a dependency brought should have the note. (`Command::update`)
- **An import of the package's own name that names no file says that nomi.toml
  has no dependency of that name,** as `import app::missing` does in the package
  `app`, and offers `nomi add`. It should say no more than that there is no such
  file. (`nomi-project` copies it, in `lacks.rs`. For `import app` alone it says
  that `app` is a directory.)

## Literals (`nomi-compile`)

- **A bracket in a string inside a hole moves the place of an error.** The
  check of a checked literal names a character of its text, and `scanStatic`
  (`vmhost/checked_literals.go`) finds it in the file by counting the brackets
  of each hole before it, those in the hole's own strings too. The error of
  `Plain"ok ${f("}")} and !"` is shown at the start of the literal, and not at
  its `!`. The parser knows where each hole ends, and should say.
- **A typed literal in a generic function that nothing calls is not tried.**
  The builder finds a literal when it lowers the function around it, and lowers
  a generic one for its calls. `Date"2026-02-34"` in one that no call reaches
  passes, where a subtype's literal beside it is refused.

## The command (`nomi-compile`)

- **A `fn main` in a file that is no entry point is reported in the wrong
  file.** When `other.nomi` has one and `main.nomi` imports it, the error is
  shown at the line and column of that function, but in `main.nomi`.
  `CheckEntryPlacement` gives the error no file, so it is the entry's. It
  should be in `other.nomi`. (`nomi-compile` copies it, in `entries.rs`.)
- **A file of which nothing parses is checked twice in a directory.** Its
  importer reports its errors, and then it is checked by itself and
  `its errors are printed above` is said of it. A file with an error that still
  has one declaration that parses is checked through its importer, as any
  should be. The walk of the imports passes over a file with no declarations
  (`discoverProject`), so `ProgramRoots` takes the file for one that nothing
  imports. (`nomi-compile` copies it, in `load::beside`.)

- **`--watch` does not see the repair of a file of which nothing parses.** The
  same walk passes over an imported file with no declarations, so after an edit
  that leaves it with a syntax error in its only declaration, it is no longer
  one of the files that are watched. The watch waits until another file
  changes. It should run again when the file is repaired. (`nomi-compile`
  copies it, in `load::beside`.)
- **A run that computes when `--watch` stops it cleans nothing up.** A file
  changes or Ctrl-C comes, and what `main` and `boot` deferred does not run,
  since the fuel that stops the computing is the cleanup's too (`within.go`). It
  does run for a `main` that waits. It should run for both, as in the Rust
  engine. What the cleanup prints is shown by neither.
- **What reaches a function that is not lowered names a test as a function,**
  `` `adds` → `sum` ``, since the walk has the test's own name and `chainStep`
  looks for `test body: ` before it. It should say `test "adds"`. (`nomi-rs`
  copies it.)
- **The failed assertion that ends `nomi run` is colored when standard output is
  a terminal,** though it is written to standard error (`Dim` and `nomiSource`
  in `rt`). `nomi run x.nomi 2> log` writes escapes to the file. Not copied:
  Rust asks of standard error.

## The REPL (`nomi-compile`)

- **An interface with a default function cannot be typed.** `lexer.IsComplete`
  takes the `end` of the function for the end of the interface, so the input
  ends there and is refused. (`nomi_syntax::complete` copies it.)
- **A generic impl that is written again leaves an earlier caller with
  neither.** After `impl Display for Box<T>` twice, or `impl Display for
  Box<Int>` twice, a function that an earlier input wrote renders a `Box<Int>`
  by its shape. It should call the new impl, as for a type with no parameters,
  and as the Rust REPL does.
- **A `boot` that fails stays in force.** Its input fails, and so does every
  one after it. An input that fails should change nothing, as in the Rust REPL.
- **Ctrl-W after the first word deletes the rest of the line too.** With the
  cursor after `one` in `one two`, the line is empty then, and Ctrl-Y does not
  bring it back. ` two` should stay, and Ctrl-Y should bring back `one`. It is
  `BackEscapeWord` of github.com/chzyer/readline. (`nomi-cli` copies it, in
  `repl/editor.rs`.)
- **An earlier line that is entered as a search found it is kept as an empty
  one.** Ctrl-R, a few letters and Enter run the line, but the history has an
  empty line for it, which the up arrow shows and which is written to
  `~/.nomi_history`. The line should be kept. (`nomi-cli` copies it, in
  `repl/history.rs`.)
- **A program run in the REPL has no standard input.** `io.read_line()` is
  `Ok(None)` at once at a terminal too, where it should wait for a line.
  (`nomi-cli` copies it, in `repl.rs`.)
- **The Delete key on an empty line ends the REPL.** The library reads it as
  Ctrl-D. It should do nothing there. (`nomi-cli` copies it, in
  `repl/keys.rs`.)
- **The REPL places a `host fn` that nothing answers in the file it makes of the
  input,** `(entry:2:9)` where a line of what the session holds is above it. It
  should count the input's own lines, as its other errors do. (`nomi-rs` copies
  it.)

## Starting a project and TypeScript types (`nomi-cli`)

- **A new member mixes the line ends of a workspace's file.** `nomi new` and
  `nomi init` add the package to `members` in lines that end with a line feed
  alone, also where every line of `nomi-workspace.toml` ends with a carriage
  return and a line feed. They should end as the others do.
- **`nomi types` writes a subtype as `unknown`**, with a comment that its
  `ToJson` is written by hand, and a subtype of std such as `PositiveInt` as
  `unknown`. Each becomes the JSON of its base, so `subtype Port Int` should be
  a `number`.
- **`nomi types` of a file of std refuses std's own types.** Go checks the file
  as one of a program and says that `Add` is a reserved name. The Rust command
  refuses the name of std's package. Both should write the types, or say that
  std has none to write.

## The server for coding agents (`nomi-mcp`)

- **A type that is asked for with a parenthesis that nothing closes ends
  `nomi mcp`.** `search_std` with `Int -> (B` overflows the stack
  (`parseType`), and the client loses its server. It should find nothing.
  (`nomi-mcp` finds nothing.)
- **`search_std` shows the `option_from` that a rule gives a type with a name
  that no program writes.** It is `fn option_from(value: base(PositiveInt)) ->
  Option<PositiveInt>` where it should be `value: Int`, so `Int ->
  Option<PositiveInt>` does not find it. (`nomi-mcp` copies it, in
  `search.rs`.)
- **A search for a function that answers a subtype finds those that answer its
  base.** `Int -> PositiveInt` has every function from `Int` to `Int` in its
  answer, and none of those need give a `PositiveInt`. (`nomi-mcp` copies it, in
  `types.rs`.)
- **`type_at`, `definition` and `references` read an old text of a file that no
  tool has named.** The server sends its language server the new text of the
  file that the call names, and says nothing of the others. A type that comes
  from another file is the one it had when that was first read. The server
  should say that a file changed on the disk. (`nomi-mcp` copies it, in
  `language.rs`.)

## The page generator (`nomi-docgen`)

- **A page with the headings `A`, `A 1` and `A` never ends.** The id of the
  third is `a-1`, which the second has, and `slugger.slug` of
  `cmd/nomi-docgen` tries `a-1` again each time. It should try `a-2`.
  (`nomi-docgen` does.)

## Compiled programs (`nomi-vm`)

- **A `.nomic` file with bytes after its program is called truncated.** `nomi
  run` and `nomi-vm` say that its header says fewer bytes than follow. Not
  copied: Rust says what `nomi_load` says of one, `x.nomic has 1 bytes after
  its program; a .nomic file ends with its program`.
