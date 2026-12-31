//! `Locale.load`: the locales whose records and texts a build for a browser
//! left out of the image, each in a file that the page fetches when a program
//! first loads its locale (internal/localefiles).
//!
//! A load parks its task as a read of a page's standard input does. The page
//! asks which files are [wanted](LocaleFiles::wanted) after each step, and hands
//! over what [came](LocaleFiles::came). A program that no page runs has none of
//! this, and nothing to load, since only a browser build leaves a locale out.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use nomi_locale::not_loaded;
use nomi_rt::{Halt, Shared, Value};

use crate::ask::{repeat, Turn, Waiting};
use crate::streams::locked;
use crate::value::Answer;
use crate::{argument, Acting, Context, Locales, Wants};

/// The files of one run, and the locale data with those that are read.
#[derive(Default)]
pub struct LocaleFiles {
    files: Mutex<BTreeMap<String, File>>,
    waiting: Shared<Waiting>,
    loaded: OnceLock<Box<Loaded>>,
}

/// A file that a load waits for or is about to take.
enum File {
    Wanted,
    Fetched,
    /// What it holds, or why there is none.
    Came(Result<Vec<u8>, String>),
}

/// The data after one more file. What came before it stays, since a call that
/// goes on may read that.
struct Loaded {
    locales: Locales,
    next: OnceLock<Box<Loaded>>,
}

impl LocaleFiles {
    /// The locales whose files the page is to fetch, each of which this answers
    /// once.
    pub fn wanted(&self) -> Vec<String> {
        let mut files = locked(&self.files);
        let wanted = files.iter_mut().filter(|x| matches!(x.1, File::Wanted));
        let taken = wanted.map(|(tag, file)| {
            *file = File::Fetched;
            tag.clone()
        });
        taken.collect()
    }

    /// Hands over the file of a locale, or why it could not be fetched.
    pub fn came(&self, tag: &str, file: Result<Vec<u8>, String>) {
        locked(&self.files).insert(tag.to_string(), File::Came(file));
        self.waiting.wake_all();
    }

    /// The data of a program whose image has `carried`, with every file that is
    /// read.
    pub fn with_loaded<'a>(&'a self, carried: &'a Locales) -> &'a Locales {
        self.last(carried).0
    }

    /// That, and where the data after the next file goes.
    fn last<'a>(&'a self, carried: &'a Locales) -> (&'a Locales, &'a OnceLock<Box<Loaded>>) {
        let mut last = (carried, &self.loaded);
        while let Some(loaded) = last.1.get() {
            last = (&loaded.locales, &loaded.next);
        }
        last
    }

    /// Adds a file to the data of a program that reads `locales` now.
    fn add(&self, locales: &Locales, tag: &str, file: &[u8]) -> Result<(), String> {
        loop {
            let (now, next) = self.last(locales);
            let locales = now.with_file(tag, file)?;
            let next = next.set(Box::new(Loaded {
                locales,
                next: OnceLock::new(),
            }));
            // Another load may have added one since.
            if next.is_ok() {
                return Ok(());
            }
        }
    }

    /// The file of a locale, or a wait for it. Those who load the same locale
    /// wait for the same fetch. One that failed is made again for the next.
    fn take(&self, cx: &dyn Context, tag: &str) -> Turn<Result<Vec<u8>, String>> {
        let wait = self.waiting.list(&cx.waker());
        let mut files = locked(&self.files);
        match files.remove(tag) {
            Some(File::Came(file)) => return Turn::Done(file),
            file => files.insert(tag.to_string(), file.unwrap_or(File::Wanted)),
        };
        Turn::Wait(Wants::Outside(wait))
    }
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    (name == "locale.locale_load_raw").then_some(|cx, a| {
        let tag = argument::<&str>(a, 0)?.to_string();
        repeat(cx, move |cx| load(cx, &tag))
    })
}

/// Reads the file of each locale on a tag's chain that has one. Answers "", or
/// what failed: `unreachable` or `unreadable`, the locale and why, with a tab
/// between them.
fn load(cx: &mut dyn Context, tag: &str) -> Result<Turn<Value>, Halt> {
    while let Some(next) = not_loaded(cx.locales()?, tag) {
        let failed = |what: &str, why: String| {
            let why = why.replace('\t', " ");
            Ok(Turn::Done(format!("{what}\t{next}\t{why}").answer()))
        };
        let Some(files) = cx.locale_files() else {
            return failed("unreachable", "this runner loads no locale files".into());
        };
        let file = match files.take(cx, &next) {
            Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
            Turn::Done(Err(why)) => return failed("unreachable", why),
            Turn::Done(Ok(file)) => file,
        };
        if let Err(why) = files.add(cx.locales()?, &next, &file) {
            return failed("unreadable", why);
        }
    }
    Ok(Turn::Done("".answer()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Caller;

    const LOAD: &str = "locale.locale_load_raw";
    const FILE: &str = "nomi-cldr\t7\ncldr\t48.2\nlocale\tpt-PT\nlocale\tpt\nbuild\tb1\n";

    /// A program whose image leaves two locales to files, which a page runs when
    /// there are `files`.
    fn caller(files: Option<&Shared<LocaleFiles>>) -> Caller {
        let image = "nomi-cldr\t7\ncldr\t48.2\navailable\ten,pt,pt-PT\nremote\tpt,pt-PT\n\
            parent\tpt-AO\tpt-PT\nlocale\tund\nbuild\tb1\n";
        Caller {
            locales: Some(Locales::decode(image.as_bytes()).unwrap()),
            locale_files: files.cloned(),
            ..Caller::default()
        }
    }

    /// The text that a load answers.
    fn text(value: Value) -> String {
        argument::<&str>(&[value], 0).unwrap().to_string()
    }

    #[test]
    fn a_file_is_fetched_once_for_all_who_load_it() {
        let files = Shared::<LocaleFiles>::default();
        let mut caller = caller(Some(&files));
        let loads = ["pt-AO", "pt-PT"].map(|tag| caller.begin(LOAD, &[tag.answer()]));
        assert_eq!(files.wanted(), ["pt-PT"]);
        assert!(files.wanted().is_empty());
        files.came("pt-PT", Ok(FILE.into()));
        for load in loads {
            assert_eq!(text(caller.finish(load)), "");
        }
        // The file had its parent too.
        assert_eq!(text(caller.call(LOAD, &["pt".answer()])), "");
        assert!(files.wanted().is_empty());
    }

    #[test]
    fn a_load_says_what_failed_and_may_be_made_again() {
        let files = Shared::<LocaleFiles>::default();
        let mut caller = caller(Some(&files));
        for (file, said) in [
            (Err("no\tnet".to_string()), "unreachable\tpt\tno net"),
            (
                Ok("<html>".into()),
                "unreadable\tpt\tit is not a locale file `nomi build --web` wrote",
            ),
            (Ok(FILE.into()), ""),
        ] {
            let load = caller.begin(LOAD, &["pt".answer()]);
            assert_eq!(files.wanted(), ["pt"]);
            files.came("pt", file);
            assert_eq!(text(caller.finish(load)), said);
        }
    }

    #[test]
    fn a_program_that_no_page_runs_loads_no_file() {
        let mut caller = caller(None);
        assert_eq!(text(caller.call(LOAD, &["pl".answer()])), "");
        let said = "unreachable\tpt\tthis runner loads no locale files";
        assert_eq!(text(caller.call(LOAD, &["pt".answer()])), said);
    }
}
