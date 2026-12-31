//! The line that is typed at the REPL's prompt. The keys and what each does are
//! those of github.com/chzyer/readline.

use std::io::Read;
use std::ops::Range;

use super::history::History;
use super::keys::{self, Key};
use super::screen::{Screen, Shown};

/// How a line ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    Entered(String),
    /// Ctrl-D on an empty line, or the input's end.
    End,
    Interrupted,
}

/// What the editor asks of the terminal.
pub trait Terminal {
    fn write(&mut self, octets: &[u8]);
    /// How many columns it has, or 0 when that is not known.
    fn columns(&self) -> usize;
    /// Stops this process, until its shell lets it go on.
    fn suspend(&mut self);
}

pub struct Editor {
    history: History,
    text: Vec<char>,
    /// The cursor, by the character it is on.
    at: usize,
    killed: Vec<char>,
    search: Option<Search>,
}

/// A search through the history, which shows what it finds as the line.
struct Search {
    is_back: bool,
    wanted: Vec<char>,
    /// The line that was shown before.
    from: usize,
    found: Range<usize>,
    fails: bool,
}

/// What a key comes to.
enum Did {
    Edited,
    /// It is refused, or does nothing.
    Rings,
    Ends(Line),
    Clears,
    Suspends,
}

impl Editor {
    pub fn new(history: History) -> Editor {
        Editor {
            history,
            text: Vec::new(),
            at: 0,
            killed: Vec::new(),
            search: None,
        }
    }

    /// Reads a line, which it shows after `prompt` as it is edited.
    pub fn read(
        &mut self,
        prompt: &str,
        input: &mut impl Read,
        terminal: &mut impl Terminal,
    ) -> Line {
        let mut screen = Screen::default();
        loop {
            let shown = screen.draw(&self.shown(prompt), terminal.columns());
            terminal.write(shown.as_bytes());
            let did = match keys::next(input) {
                Some(key) => self.press(key),
                None if self.text.is_empty() => Did::Ends(Line::End),
                None => self.press(Key::Enter),
            };
            match did {
                Did::Edited => {}
                Did::Rings => terminal.write(b"\x07"),
                Did::Clears => {
                    terminal.write(b"\x1b[H");
                    screen = Screen::default();
                }
                Did::Suspends => {
                    terminal.write(screen.leave().as_bytes());
                    terminal.suspend();
                }
                Did::Ends(line) => {
                    let said = match line {
                        Line::Entered(_) => "",
                        Line::End => "exit",
                        Line::Interrupted => "^C",
                    };
                    self.at = self.text.len();
                    let shown = screen.draw(&self.shown(prompt), terminal.columns());
                    terminal.write(format!("{shown}{said}\n").as_bytes());
                    self.text.clear();
                    self.at = 0;
                    return line;
                }
            }
        }
    }

    fn shown<'a>(&'a self, prompt: &'a str) -> Shown<'a> {
        let search = self.search.as_ref();
        Shown {
            prompt,
            text: &self.text,
            at: self.at,
            marked: search.map_or(0..0, |x| x.found.clone()),
            below: search.map(|x| {
                let fails = if x.fails { "failing " } else { "" };
                let way = if x.is_back { "bck" } else { "fwd" };
                let wanted: String = x.wanted.iter().collect();
                format!("{fails}{way}-i-search: {wanted}")
            }),
        }
    }

    fn press(&mut self, key: Key) -> Did {
        if self.search.is_some() {
            match key {
                Key::Char(c) => return self.search_for(|wanted| wanted.push(c)),
                Key::Backspace => return self.search_for(|wanted| _ = wanted.pop()),
                Key::SearchBack | Key::SearchForward => {}
                Key::Interrupt | Key::Cancel => {
                    let from = self.search.take().map_or(0, |x| x.from);
                    let text = self.history.go_to(from);
                    self.show(text);
                    return Did::Edited;
                }
                // Any other ends it, and does what it does in what was found.
                _ => self.search = None,
            }
        }
        let did = self.edit(key);
        if matches!(did, Did::Edited) && self.search.is_none() {
            self.history.edit(&self.text);
        }
        did
    }

    fn edit(&mut self, key: Key) -> Did {
        let end = self.text.len();
        match key {
            Key::Char(c) => {
                self.text.insert(self.at, c);
                self.at += 1;
            }
            Key::Enter => {
                self.history.enter(&self.text);
                return Did::Ends(Line::Entered(self.text.iter().collect()));
            }
            Key::Interrupt => {
                self.history.start_again();
                return Did::Ends(Line::Interrupted);
            }
            Key::Delete if end == 0 => {
                self.history.start_again();
                return Did::Ends(Line::End);
            }
            Key::Delete if self.at == end => return Did::Rings,
            Key::Delete => self.kill(self.at..self.at + 1),
            Key::Backspace if end == 0 => return Did::Rings,
            Key::Backspace => {
                if let Some(before) = self.at.checked_sub(1) {
                    self.text.remove(before);
                    self.at = before;
                }
            }
            Key::Back => self.at = self.at.saturating_sub(1),
            Key::Forward => self.at = (self.at + 1).min(end),
            Key::WordBack => self.at = self.word_before(),
            Key::WordForward => self.at = self.word_after(self.at + 1).unwrap_or(end),
            Key::Start => self.at = 0,
            Key::End => self.at = end,
            Key::Previous | Key::Next => match self.history.go(key == Key::Previous) {
                Some(text) => self.show(text),
                None => return Did::Rings,
            },
            Key::KillToEnd => self.kill(self.at..end),
            Key::KillToStart if self.at > 0 => self.kill(0..self.at),
            Key::KillWord if self.at < end => {
                let is_break = |x: &char| !is_of_word(*x);
                let breaks = self.text[self.at..].iter().take_while(|x| is_break(x));
                let word = self.at + breaks.count();
                // The character before the next word stays.
                let to = self.word_after(word + 1).map_or(end, |next| next - 1);
                self.kill(self.at..to);
            }
            Key::KillWordBack if self.at > 0 => match self.word_before() {
                // At the first word this takes the whole line
                // (rust/go-defects.md).
                0 => {
                    self.text.clear();
                    self.at = 0;
                }
                from => self.kill(from..self.at),
            },
            Key::KillToStart | Key::KillWord | Key::KillWordBack => {}
            Key::Yank => {
                let at = self.at;
                self.text.splice(at..at, self.killed.iter().copied());
                self.at += self.killed.len();
            }
            Key::Transpose if end < 2 => self.at = end,
            Key::Transpose => {
                self.at = self.at.clamp(1, end - 1);
                self.text.swap(self.at - 1, self.at);
                self.at += 1;
            }
            Key::SearchBack | Key::SearchForward => {
                let is_back = key == Key::SearchBack;
                let from = self.history.at();
                match &mut self.search {
                    Some(search) => {
                        (search.is_back, search.from) = (is_back, from);
                        self.search_on(false);
                    }
                    None => {
                        self.search = Some(Search {
                            is_back,
                            wanted: Vec::new(),
                            from,
                            found: 0..0,
                            fails: false,
                        });
                    }
                }
            }
            Key::Clear => return Did::Clears,
            Key::Suspend => return Did::Suspends,
            Key::Cancel => {}
            Key::Other => return Did::Rings,
        }
        Did::Edited
    }

    /// Shows `text` as the line, with the cursor after it.
    fn show(&mut self, text: Vec<char>) {
        self.at = text.len();
        self.text = text;
    }

    /// Deletes these characters, for `Yank` to put back.
    fn kill(&mut self, range: Range<usize>) {
        self.at = range.start;
        self.killed = self.text.drain(range).collect();
    }

    /// Where the word starts that the cursor is after or in.
    fn word_before(&self) -> usize {
        let mut starts = (1..self.at).rev().filter(|&i| self.starts_word(i));
        starts.next().unwrap_or(0)
    }

    /// Where the first word starts from `from` on.
    fn word_after(&self, from: usize) -> Option<usize> {
        (from..self.text.len()).find(|&i| self.starts_word(i))
    }

    /// Whether a word starts at `i`, which is not the first character.
    fn starts_word(&self, i: usize) -> bool {
        is_of_word(self.text[i]) && !is_of_word(self.text[i - 1])
    }

    /// Changes what is searched for, and looks for that.
    fn search_for(&mut self, change: impl FnOnce(&mut Vec<char>)) -> Did {
        if let Some(search) = &mut self.search {
            change(&mut search.wanted);
            search.fails = false;
        }
        self.search_on(true);
        Did::Edited
    }

    /// Looks for the next line with what is searched for, from the cursor on.
    /// `is_new` is whether where the cursor is may be the start of a match.
    fn search_on(&mut self, is_new: bool) {
        let Some(search) = &mut self.search else {
            return;
        };
        let wanted = &search.wanted;
        if wanted.is_empty() {
            return;
        }
        let shown = self.history.at();
        let mut at = Some(shown);
        while let Some(i) = at {
            let Some(line) = (i <= self.history.last()).then(|| self.history.line(i)) else {
                break;
            };
            let count = if is_new { wanted.len() } else { 0 };
            let mut places = line.windows(wanted.len()).enumerate();
            let is_it = |(_, x): &(usize, &[char])| *x == wanted.as_slice();
            let found = match (search.is_back, i == shown) {
                (true, true) => {
                    let to = (self.at + count).min(line.len());
                    places.rfind(|x| is_it(x) && x.0 + wanted.len() <= to)
                }
                (true, false) => places.rfind(is_it),
                (false, true) => {
                    let from = self.at.saturating_sub(count);
                    places.find(|x| is_it(x) && x.0 >= from)
                }
                (false, false) => places.find(is_it),
            };
            if let Some((start, _)) = found {
                search.found = start..start + wanted.len();
                search.fails = false;
                let to = if search.is_back {
                    start
                } else {
                    search.found.end
                };
                self.text = self.history.go_to(i);
                self.at = to;
                return;
            }
            at = if search.is_back {
                i.checked_sub(1)
            } else {
                Some(i + 1)
            };
        }
        search.fails = true;
    }
}

fn is_of_word(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

#[cfg(test)]
mod tests;
