// Package completion computes the completions at a position of a Nomi
// document from its analysis: the names, keywords, fields, variants,
// import paths and declarations a position can be followed by, ranked,
// each with the text accepting it inserts. The language server
// (internal/lsp) turns its items into the protocol's, and the tour's
// editors read them from the compiler in the page (cmd/nomi-wasm's
// nomiCompleteIn). Neither has a second implementation.
//
// # Stages
//
// Complete answers in three stages. classifyCompletion (completion_syntax.go)
// reparses the latest text with a sentinel at the cursor and reads what the
// position is from the tree. The candidate sources turn that position
// into candidates, reading names, scopes and types from the analyzed
// snapshot only. items then filters the candidates against what was typed,
// ranks them and renders each as an Item: its label, Kind, detail (a
// symbol's signature as hover renders it), the text it inserts and the
// byte offsets it replaces. Its documentation is rendered only when asked
// for (Item.Doc), since a list is long and a client shows one item's at a
// time.
//
// # Text that does not parse
//
// A request reads the document's latest text, which is usually mid-edit,
// and names from the snapshot's analysis (analysis.DocSnapshot), which may
// be of an older text. The analysis of a text that does not parse is the
// document manager's (analysis.DocumentManager), which parses resiliently,
// so a function whose body holds the error keeps its scopes, and a
// project's imports still resolve. completionPositions maps the latest
// text's positions into the analyzed text's. The language server answers
// from the last finished analysis; the tour's editors analyze the text
// they send in a document manager of their own before each request, so
// both read the same kind of analysis through the same code.
//
// # What it reads besides the document
//
// Env holds the rest: the document manager, for the project root, the
// other open documents and indexed files a name can be imported from, and
// a file's public names; the stdlib; whether the client inserts snippets;
// and how to read a project file's text, for a typed literal's examples. An
// item whose acceptance adds an import names it (Item.Import), and the
// client computes the edit, as the language server does with its import
// rendering.
//
// Kind is numbered as the Language Server Protocol numbers its item kinds,
// so the server sends one as it is, and Kind.Word names each for the tour.
// TestEveryKindHasAWord holds the words to the kinds.
package completion
