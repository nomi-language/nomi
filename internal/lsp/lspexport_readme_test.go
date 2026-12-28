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
- ''texts.jsonl'': each different text its answers hold, ''{"n":0,"text":"..."}''.
  An answer gives the number ''n''.
- one file per kind of question, named below, with a row per question in the
  order they were asked. A kind with no row has no file.

The set is the first part of the id:

- ''files/<path>'': a tracked ''.nomi'' file, open alone in its project.

## program.json

- ''base'': the directory of the repository the project is in, ''.'' for the
  repository itself. The project's files are there. ''""'' is a project that is
  not in the repository, whose every file is in ''files''.
- ''files'': the text of each file on disk, by its path in the project.
- ''document'': the document a place with no file is in.
- ''open'': the documents open in the editor, each with its text, or ''null''
  for the text of its file. They were opened in the order of their names.
- ''sha256'': the hash of the document's text.
- ''snippets'': whether the client accepts completion snippets.

The project is the folder the editor opened. The client accepts related places
in diagnostics and edits that create files.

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

The positions asked are the start of every token of the lexer but line breaks
and comments, a typed literal's at its tag. At an identifier (the tokens
''IDENT'' and ''TYPE_IDENT'') every answer has a row. At another token a null
answer has none.

| File | Question | Answer |
|---|---|---|
| ''hover'' | ''textDocument/hover'' | ''range'', and ''text'', a number |
| ''definition'' | ''textDocument/definition'' | the locations; one is a list of one |
`
