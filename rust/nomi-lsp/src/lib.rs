//! The language server.
//!
//! `nomi-lsp` speaks the Language Server Protocol on its standard streams.
//!
//! # Threads
//!
//! One thread reads the messages and does what they say in order ([`server`]).
//! It never waits. One writes, so the client gets the messages in the order
//! they were sent. One checks the programs and publishes what is wrong
//! ([`checker`]). One lowers the open files behind it ([`lowering`]). One reads
//! the closed files of the folder ([`index`]). Each request has a thread too. The client can take a request back.
//!
//! # What an answer is from
//!
//! A [`document::Document`] is one text of a file, and an edit makes another.
//! A request gets the ones that are open when it comes and keeps them, so
//! nothing it reads changes. An outline, a lens, a link and a formatting need
//! the text alone, and are always of the current one. A check starts from a
//! clone of std's files, which holds what is known of their declarations, and
//! adds the program's. A file whose text is that of the check before keeps its tree.
//! Nothing else is taken from an earlier check. Of a file with syntax errors it
//! has what the parser recovers.
//!
//! An edited file is checked by itself first, so that its errors come at once,
//! and then its program is ([`checker`]).
//!
//! What asks about a name reads a checked program, a [`view::View`]. The
//! checker makes one at each check and never changes it. A request gets it
//! from a [`reading::Reader`], which asks the checker on the channel that the
//! edits go on, so the program has every edit that the client sent before the
//! request. After [`server::Server::wait`], two seconds in an editor, it takes
//! the last program there is, which is of an earlier text. When there is none,
//! as for a file that was just opened, it goes on waiting, since an empty
//! answer would say that there is nothing to find. So does a request whose
//! answer edits the text, as a rename and a code action do. When the client
//! edits after it asked, the program is of a later text, and such a request
//! is refused and asks to be sent again: no edit is ever made of a text that
//! has changed since.
//!
//! An editor asks for the colors of names ([`tokens`]) after each edit. They
//! need no body of another file, so [`reading::Reader::own`] gives them the
//! check of the edited file by itself, and they do not wait for the program.
//! The hints between the code and the values of a paused program read the same.
//!
//! # What the lowered program says
//!
//! The effects of a call, a literal that its type refuses and a body that a run
//! would refuse are known once the program is lowered. [`lowering`] does that
//! for each open file, as the program that starts in it, when the edits have
//! ended for some time. A hover and the colors have the effects from then on,
//! and wait for none. The errors are published with those of the check, and
//! the editor is told to ask for the colors again.
//!
//! A call through an interface has the effects of the implementations that the
//! program has values of. In a file alone, a function that is handed a `Conn`
//! has none of its caller's. The errors of an `[effects]` table are said where
//! the code is, and in `nomi.toml` where a list of it is wrong.
//!
//! # What the effects say
//!
//! A hover on a call has the effects of it, each through which functions and
//! whether `nomi.toml` allows it. A hover on a function's name has those that
//! the function can have, with a refused one written out and the others by
//! name. One that nothing calls has them too, since a walk starts at it as well
//! (`nomi_effects::Program::every_walk`). A call that acts through a value it
//! is given says that it does, and one through an interface of which only some
//! implementations act says that it may. The name of what can act has the
//! modifier `effect` in the colors, which an editor draws bold.
//!
//! A file takes what its own lowering says first, and then what those of the
//! other open files do.
//!
//! # Manifests and catalogs
//!
//! A `nomi.toml`, a `nomi-workspace.toml` and a catalog of translations are
//! documents too. [`inputs`] says which a file is, and what the answers there
//! are read from. An open manifest is what every reading of the project has in
//! place of the file (`Settings::edited`), so an edit of one checks and lowers
//! the open files again before it is saved. What is wrong with one is put
//! together from all the programs that say something of it ([`checker`]).
//!
//! [`manifests`] answers in the first two. What a name in a list of effects is
//! there for comes from what all the programs of the project reach, which
//! `nomi effects` works out from the files on the disk
//! ([`manifests::Reaches`]). The names that nothing needs are hints, each with
//! the edit that takes it out. [`catalogs`] says what an entry translates and
//! whether it is current, and colors its text.
//!
//! # A name's places
//!
//! `nomi-query` says what a name stands for. [`references::mentions`] finds
//! every place of that in the project, and references, highlights, renames and
//! callers are made of it. A program does not reach every file of a project,
//! so it reads one for each package, and knows a thing of one in another by
//! where it is defined. The next search reads the same ones ([`view::Views`]).
//! It says what each name of a file is too, which [`tokens`] numbers.
//!
//! # Functions that no text holds
//!
//! A `derive` and a type with a rule have functions that nobody writes. The
//! place of one is that of the text that caused it (nomi-check crate doc,
//! "Impls"), so a definition leads to the `derive` or to the type. A search for
//! implementations has the impl of a `derive`. A rename of `option_from` is
//! refused, since the text has uses of it and no declaration.
//!
//! # Hovers and signature help
//!
//! `nomi-hover` has the text of both, from the same checked program, and
//! [`hover`] gives it a range.
//!
//! # Hints and values
//!
//! [`hints`] walks the tree of a file and writes what the checker recorded of
//! each binding and each call, in the words of `nomi-hover`. The type after each
//! stage of a pipe is one of them ([`pipes`]). [`inline_values`] names what a
//! debugger looks up, and knows no value.
//!
//! # Completion
//!
//! `nomi-complete` has the items. They are of the document's current text with
//! the names and the types of the last checked program, so a completion is
//! right while the text does not parse. The files of the package that the
//! program does not read, because nothing imports them yet, come from [`index`]. [`completion`] writes the items, and
//! keeps the documentation of the last list for `completionItem/resolve`.
//! [`import_edit`] has the edit that adds an import.
//!
//! In a project that does not load, as one whose dependency is not there, a
//! completion reads a program of the package alone, which is checked for that
//! request.
//!
//! # Code actions
//!
//! [`actions`] has the fixes of a diagnostic, the changes of the code in a
//! range and those of a file's imports. An action has its edit when it is
//! offered: there is nothing to resolve and no command. A fix is made from the
//! problem that the parser or the checker holds, or a lowering found
//! ([`diagnostics::Carried`]). One that changes what the lists of effects allow
//! is an edit of `nomi.toml`, which `nomi-effects` writes. A translation that is
//! missing or old is written in its catalog. A change of the code writes a
//! tree with `nomi-format`, and is not offered for a declaration that does not
//! parse.
//!
//! # Places
//!
//! The syntax and the checker count bytes and the protocol UTF-16 units. Only
//! [`position`] turns one into the other, as an answer is written.
//!
//! # What it does not do yet
//!
//! It answers what [`server`] says when it starts and nothing else. An import
//! finds no document that was never saved. What the programs of a project reach
//! is by the manifest on the disk, whatever an open one says.
//! A hover does not say the value that a literal has when it runs. A pattern of an `embed` leads
//! to no file: the checker says which files the whole declaration holds, and
//! not which pattern matched one. The label of a record's field is known at its
//! own place alone: no declaration joins it to the others, so it has no
//! references and a rename refuses it.
//! No action adds the annotation that would make a value fit. Where nothing decides the type of an unknown function's result, the
//! function that is generated for it gives an `Int`, which is what the checker
//! closes the type with.

pub mod actions;
pub mod calls;
pub mod catalogs;
pub mod checker;
pub mod completion;
pub mod definition;
pub mod diagnostics;
pub mod document;
pub mod file_rename;
pub mod hints;
pub mod hover;
pub mod implementation;
pub mod import_edit;
pub mod index;
pub mod inline_values;
pub mod inputs;
pub mod lenses;
pub mod library;
pub mod links;
pub mod lowering;
pub mod manifests;
pub mod pipes;
pub mod position;
pub mod reading;
pub mod recover;
pub mod references;
pub mod rename;
pub mod rpc;
pub mod server;
pub mod settings;
pub mod symbols;
pub mod tokens;
pub mod type_definition;
pub mod uri;
pub mod view;

use std::io::{self, BufReader, BufWriter};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::thread;

use serde_json::Value;

use library::Library;
use rpc::Read;
use server::{Next, Server};

/// Serves the client on the process's standard streams until it leaves, and
/// answers the status to end with.
pub fn serve() -> Result<u8, String> {
    let library = Library::load();
    let (out, messages) = channel::<Value>();
    let writer = thread::spawn(move || {
        let mut to = BufWriter::new(io::stdout());
        // When the client reads no more, the reader finds the end of its own.
        for message in messages.into_iter().take_while(|x| !x.is_null()) {
            if rpc::write(&mut to, &message).is_err() {
                return;
            }
        }
    });
    let mut server = Server::new(Arc::new(library), out.clone());
    let mut from = BufReader::new(io::stdin());
    let status = loop {
        match rpc::read(&mut from).map_err(|why| format!("reading a message: {why}"))? {
            Read::Message(message) => match server.handle(message) {
                Next::Read => {}
                Next::Exit(status) => break status,
            },
            Read::Malformed(why) => server.malformed(why),
            Read::End => break 1,
        }
    };
    // What was sent before is written, and a check that still runs is left.
    _ = out.send(Value::Null);
    _ = writer.join();
    Ok(status)
}
