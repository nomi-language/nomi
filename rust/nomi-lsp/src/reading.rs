//! How a request gets the checked program that it reads.
//!
//! It asks the checker, on the channel that the edits go on, so the program is
//! of every edit that the client sent before the request. It waits for that at
//! most [`Reader::wait`] and then takes the last program with the file, which
//! is of an earlier text. An answer that edits the text must not be from that
//! one ([`At::is_current`]).

use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::Duration;

use nomi_check::arena::FileId;
use nomi_syntax::token::Pos;
use serde_json::Value;

use crate::checker::{Ask, Part, Task};
use crate::document::Document;
use crate::library::{module_of, Library};
use crate::position::{Lines, Position};
use crate::view::{View, Views};

/// A place in a checked program, which is what most requests are about.
pub struct At {
    pub view: Arc<View>,
    pub file: FileId,
    pub pos: Pos,
}

impl At {
    /// Whether the program is of the document's text.
    pub fn is_current(&self, document: &Document) -> bool {
        self.view.text(self.file) == document.text
    }
}

#[derive(Clone)]
pub struct Reader {
    pub checker: Sender<Task>,
    pub views: Arc<Views>,
    pub library: Arc<Library>,
    pub wait: Duration,
}

impl Reader {
    /// The place that `position`, of a request, is in `document`. None when
    /// its program does not load.
    pub fn at(&self, document: &Document, position: &Value) -> Option<At> {
        let view = self.view(document)?;
        let file = view.file(&document.path)?;
        let number = |x: &Value| x.as_u64().unwrap_or_default() as u32;
        let position = Position {
            line: number(&position["line"]),
            character: number(&position["character"]),
        };
        let pos = Lines::new(view.text(file)).pos(position);
        Some(At { view, file, pos })
    }

    fn view(&self, document: &Document) -> Option<Arc<View>> {
        if let Some(module) = module_of(&document.path) {
            // Another version of std is not checked.
            let is_own = self.library.text(&module) == Some(&document.text);
            return is_own.then(|| self.library.view());
        }
        let (answer, answers) = channel();
        self.ask(&document.path, None, answer);
        match answers.recv_timeout(self.wait) {
            Ok(parts) => parts.into_iter().next().map(|x| x.view),
            Err(_) => self.views.with(&document.path),
        }
    }

    /// The programs with every file of the project of the file at `path` that
    /// may write `name`. It waits for them however long they take, since a
    /// part of the project is no answer.
    pub fn project(&self, path: &Path, name: &str) -> Vec<Part> {
        if module_of(path).is_some() {
            let view = self.library.view();
            let files = view.sources.ids().collect();
            return vec![Part { view, files }];
        }
        let (answer, answers) = channel();
        self.ask(path, Some(name.to_string()), answer);
        answers.recv().unwrap_or_default()
    }

    fn ask(&self, path: &Path, name: Option<String>, answer: Sender<Vec<Part>>) {
        let path = path.to_path_buf();
        // A checker that has stopped drops the sender, and the wait ends.
        _ = self.checker.send(Task::Ask(Ask { path, name, answer }));
    }
}
