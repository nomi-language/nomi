package lsp

// exportReadme is the export's README.md, with two single quotes for a
// backquote, which a Go raw string cannot hold.
const exportReadme = `# The Nomi language server's answers

Written by ''TestLSPExport'' (''internal/lsp/lspexport_test.go''). For each program
the Go language server opens, this tree holds the questions an editor asks and
the server's answers. A language server in another language is right when it
gives the same answers.

Two runs over one source tree write the same bytes. The questions were put to
the handlers after the program was checked and lowered, so no answer depends on
timing. Nothing here depends on the machine.

## Files

''index.json'' has every program's id and how many rows each of its files has,
and the totals by set.

A program is one state of one project. Its directory is its id, and holds:

- ''program.json'': the project, and what the client had open.
- ''texts.jsonl'', ''items.jsonl'' and ''signatures.jsonl'': each different text,
  completion item and signature list its answers hold, once, as
  ''{"n":0,"text":"..."}''. An answer gives the number ''n''.
- one file per kind of question, named below, with a row per question in the
  order they were asked. A kind with no row has no file.

The set is the first part of the id:

- ''files/<path>'': the questions about one tracked ''.nomi'' file, in its
  project.
- ''projects/<directory>'': the questions about a whole project, and those about
  its ''nomi.toml'' and its catalogs.
- ''snippets/<package>/<test>/<n>'': the state a Go test of ''internal/lsp'' or
  ''internal/completion'' asked its questions in, and those questions. A state of
  over 32 KB is left out: it is one shape generated many times over.
- ''broken/<file>/<n>-grown'': a file typed as far as its ''n''-th cut.
  ''broken/<file>/<n>-line'': the whole file, with the line of the cut typed
  again as far as the cut and its brackets closed as an editor closes them. The
  cursor is at the cut, where the first row of ''hover'', ''signature'' and
  ''completion'' is asked.
- ''edits/00-before'', ''edits/<n>-<edit>/after'' and ''.../undone'': a generated
  project of which three files are open. The edits are made and undone in order
  on one server, which must then answer as a server that opened the same texts.

## program.json

- ''base'': the directory of the repository the project is in, ''.'' for the
  repository itself. The project's files are there. ''""'' is a project that is
  not in the repository, whose every file is in ''files''.
- ''files'': the text of each file on disk, by its path in the project.
- ''folder'': the directory of the project the editor opened, left out when it is
  the project's own.
- ''document'': the document a place with no file is in, ''""'' for none.
- ''all'': whether every ''.nomi'' file under the project is open, each with the
  text of its file.
- ''open'': the text of each open document that is not its file's.
- ''sha256'': the hash of the document's text.
- ''snippets'': whether the client accepts completion snippets.
- ''no_create'': the client accepts no edit that creates a file.
- ''no_related'': the client reads no related places in diagnostics, so the
  server writes them into the message.

## Places

A position is ''line:column'', both from 1. **Columns are bytes**, not the UTF-16
units of the protocol. A range is ''12:8-12:13'', its end past the last byte.

A place in a file other than ''document'' starts with the file: ''store.nomi:3:5''.
A file is named by its path in the project, a file of the standard library
outside the project as ''<std>/io.nomi'', and any other file of the repository as
''<root>/lib/x.nomi''. In a text, such as a message, the project's directory is
left out, and those two are written the same way. The file alone stands for all
of it.

Lists of locations are in order of file, line and column.

## Rows

''{"at":"12:8","answer":...}''. ''at'' is where the question was asked, and is
left out when it is about the whole document. A request that failed has
''"error":"<message>"'' in place of the answer. ''null'' is the protocol's null.

A question with more to it than a place has that beside ''at'': the table names
it.

The positions asked are the start of every token of the lexer but line breaks
and comments, a typed literal's at its tag, and the start of every semantic
token. At an identifier (the tokens ''IDENT'' and ''TYPE_IDENT'') every answer has a
row. At another token a null answer has none, and only the questions marked *
are asked, in a text of over 32 KB at one such token in 50. A question marked *decl* is asked where a name is declared, and at one
identifier in 50. One marked *1/50* is asked at one identifier in 50, the first
one included.

| File | Question | Asked | Answer |
|---|---|---|---|
| ''hover'' | ''textDocument/hover'' | * | ''range'', and ''text'', a number |
| ''definition'' | ''textDocument/definition'' | * | the locations; one is a list of one |
| ''type_definition'' | ''textDocument/typeDefinition'' | each | the locations |
| ''implementation'' | ''textDocument/implementation'' | each | the locations |
| ''highlight'' | ''textDocument/documentHighlight'' | each | the ranges, ''='' after one that writes the name |
| ''prepare_rename'' | ''textDocument/prepareRename'' | each | ''range'' and ''name'', the placeholder |
| ''signature'' | ''textDocument/signatureHelp'' | after each identifier, and after every ''('' and '','' of the text, those in strings and comments too | ''signatures'', a number; ''active'' and ''parameter'', from 0 |
| ''references'' | ''textDocument/references'' | decl | the locations; ''declaration'' is the request's ''includeDeclaration'' |
| ''rename'' | ''textDocument/rename'' to ''to'', a name not in the file, and at one identifier in 50 also to a name that the file declares or uses before it | decl | the edits |
| ''calls'' | ''textDocument/prepareCallHierarchy'' | decl | the items; no row where there is none |
| ''incoming_calls'' | ''callHierarchy/incomingCalls'' of each item | decl | the callers, ''calls'' the ranges in the caller's file |
| ''outgoing_calls'' | ''callHierarchy/outgoingCalls'' of each item | decl | the callees, ''calls'' the ranges in the item's file |
| ''completion'' | ''textDocument/completion'', opened by the character ''trigger'' if it has one | after 1/50 | ''range'' of the first item's edit, ''items'', numbers in the order given, and ''incomplete'' |
| ''resolve'' | ''completionItem/resolve'' of ''item'', one item in 25 of each completion | | the documentation, a number |
| ''code_action'' | ''textDocument/codeAction'' over the range ''at'', of the kinds ''only'', with ''diagnostics'' | see below | the actions; ''edits'' is null for none |
| ''inline_values'' | ''textDocument/inlineValue'' over ''range'', paused at ''at'' | 1/50 | pairs of a line and a name, in order; see below |
| ''diagnostics'' | ''textDocument/publishDiagnostics'' | document | what the server publishes; ''related'' holds pairs of a place and a message |
| ''tokens'' | ''textDocument/semanticTokens/full'' | document | a list for each token: its range, its type, and its modifiers |
| ''hints'' | ''textDocument/inlayHint'' over ''range'' | document | the hints; ''left'' and ''right'' are its padding |
| ''symbols'' | ''textDocument/documentSymbol'' | document | the symbols, ''at'' the name and ''range'' the whole |
| ''lenses'' | ''textDocument/codeLens'' | document | the lenses; a line among the arguments is the server's own, from 1 |
| ''links'' | ''textDocument/documentLink'' | document | pairs of a range and a file |
| ''formatting'' | ''textDocument/formatting'' | document | the edits, null for a text that is formatted or does not parse |
| ''workspace_symbols'' | ''workspace/symbol'' of ''query'' | project | the symbols |
| ''file_rename'' | ''workspace/willRenameFiles'' of the pairs ''files'' | project | the edits |

The Go server decides two things anew each time, and the rows leave them out.
Inline values show a name once on a line, at any of its places there, so a row
has the line and not the column. The hover on an effect in a ''nomi.toml'' names one
way to each call, a line that starts with "reached from", which its text here
does not have.

''kind'', ''severity'' and ''tags'' are the protocol's numbers. A field that is false
or empty is left out.

Edits are pairs of a place and the text put there, by file and in order. A
file's name alone is a file that is created.

Code actions are asked for each diagnostic, over its range and with it as the
context, of the kind ''quickfix''; over the whole document with every diagnostic,
of the kind ''source''; and at one identifier in 50, of the kind ''refactor''.

In ''broken'' and ''edits'' one identifier in 5 is asked, and each that declares a
name; the costly questions are asked at one in 250, and other tokens are not
asked. In ''snippets'' the questions about the document are asked of every open
one, and a text a test opens or lexes is asked about as a file is. A question a
test asked is asked as the test wrote it, so its position may be anywhere, and a
null answer has a row. ''<test>'' is the test's function, or the helper that
started its subtests.

In a project's rows every place names its file. Its ''diagnostics'' are those the
server publishes in files that are not Nomi. ''hover'', ''definition'', ''references''
and, after it, ''completion'' are asked at each word of its manifests and catalogs.
`
