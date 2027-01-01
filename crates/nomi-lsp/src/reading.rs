//! How a request gets the checked program that it reads.
//!
//! It asks the checker, on the channel that the edits go on, so the program is
//! of every edit that the client sent before the request. After
//! [`Reader::wait`] it takes the last program with the file, which is of an
//! earlier text. Where there is none, as for a file that was just opened, or
//! where the answer edits the text ([`Reader::takes_older`]), it waits for the
//! check however long that takes. So no answer is empty because the check was
//! slow. The program can be of a later text too, when the client edits after
//! it asked, and an answer that edits must not be from that one
//! ([`At::is_current`]).

use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::Duration;

use nomi_check::arena::FileId;
use nomi_syntax::token::Pos;
use serde_json::Value;

use crate::checker::{Ask, Part, Reads, Task};
use crate::document::Document;
use crate::library::{is_root, module_of, Library};
use crate::position::{Lines, Position};
use crate::view::{View, Views};

/// A place in a checked program, which is what most requests are about.
pub struct At {
    pub view: Arc<View>,
    pub file: FileId,
    pub pos: Pos,
}

impl At {
    /// The place that `position`, of a request, is in the file at `path`.
    pub fn new(view: Arc<View>, path: &Path, position: &Value) -> Option<At> {
        let file = view.file(path)?;
        let number = |x: &Value| x.as_u64().unwrap_or_default() as u32;
        let position = Position {
            line: number(&position["line"]),
            character: number(&position["character"]),
        };
        let pos = Lines::new(view.text(file)).pos(position);
        Some(At { view, file, pos })
    }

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
    /// Whether the last program with the file will do after that long.
    pub takes_older: bool,
}

impl Reader {
    /// The place that `position`, of a request, is in `document`. None when
    /// its program does not load.
    pub fn at(&self, document: &Document, position: &Value) -> Option<At> {
        self.at_place(&document.path, Some(&document.text), position)
    }

    /// [`Reader::at`] in the file at `path`, whose `text` is the editor's when
    /// it is open.
    pub fn at_place(&self, path: &Path, text: Option<&str>, position: &Value) -> Option<At> {
        At::new(self.view(path, text)?, path, position)
    }

    /// `document` in a program that has its bodies, and may have no other. An
    /// edit is in it as soon as the edited file is checked.
    pub fn own(&self, document: &Document) -> Option<At> {
        let view = self.read(&document.path, Some(&document.text), Reads::Own)?;
        let file = view.file(&document.path)?;
        let pos = Pos::new(1, 1);
        Some(At { view, file, pos })
    }

    /// The program that the file at `path` is checked in.
    pub fn view(&self, path: &Path, text: Option<&str>) -> Option<Arc<View>> {
        self.read(path, text, Reads::Program)
    }

    fn read(&self, path: &Path, text: Option<&str>, reads: Reads) -> Option<Arc<View>> {
        if let Some(module) = module_of(path) {
            // Another version of std is not checked.
            let is_own = text.is_none_or(|x| self.library.text(&module).is_some_and(|y| x == y));
            return is_own.then(|| self.library.view());
        }
        let (answer, answers) = channel();
        self.ask(path, reads, answer);
        let first = |parts: Vec<Part>| parts.into_iter().next().map(|x| x.view);
        if let Ok(parts) = answers.recv_timeout(self.wait) {
            return first(parts);
        }
        let older = self.takes_older.then(|| self.views.with(path)).flatten();
        older.or_else(|| first(answers.recv().unwrap_or_default()))
    }

    /// The programs with every file of the project of the file at `path` that
    /// may write `name`, or of all the projects in the folder there. It waits
    /// for them however long they take, since a part of the project is no
    /// answer.
    pub fn project(&self, path: &Path, name: &str) -> Vec<Part> {
        if module_of(path).is_some() || is_root(path) {
            let view = self.library.view();
            let files = view.sources.ids().collect();
            return vec![Part { view, files }];
        }
        let (answer, answers) = channel();
        self.ask(path, Reads::Project(name.to_string()), answer);
        answers.recv().unwrap_or_default()
    }

    fn ask(&self, path: &Path, reads: Reads, answer: Sender<Vec<Part>>) {
        let path = path.to_path_buf();
        // A checker that has stopped drops the sender, and the wait ends.
        _ = self.checker.send(Task::Ask(Ask {
            path,
            reads,
            answer,
        }));
    }
}
