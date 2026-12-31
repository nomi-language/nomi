//! Calls the functions that a program exports, as a page and a WASI reactor do
//! (vmrunner/exports_test.go).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nomi_check::arena::FileId;
use nomi_compile::{Refused, Setting};
use nomi_rt::Shared;
use nomi_vm::{Host, Instance, Outcome, Program, Pumped, Unanswered};

/// A loaded program, and what it has written.
struct Loaded {
    instance: Instance,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Loaded {
    fn call(&mut self, name: &str, args: &str) -> Result<String, String> {
        self.limited(name, args, None).map_err(|no| no.why)
    }

    fn limited(
        &mut self,
        name: &str,
        args: &str,
        limit: Option<Duration>,
    ) -> Result<String, Unanswered> {
        self.instance.call(name, args, limit)?;
        self.instance.finish()
    }

    fn printed(&self) -> String {
        String::from_utf8(std::mem::take(&mut self.written.lock().unwrap())).unwrap()
    }
}

/// Loads the program `text`, and answers what its boot and its `main` came to.
fn load(text: &str) -> (Loaded, Result<String, String>) {
    let mut sources = nomi_compile::std::shared().clone();
    let main = sources.add("", "calls", text).expect("it parses");
    sources.entry = Some(main);
    let names: BTreeMap<FileId, String> = BTreeMap::from([(main, "calls.nomi".to_string())]);
    let setting = Setting {
        names: &names,
        paths: &names,
        root: "",
        manifest: None,
    };
    let made = nomi_compile::compile(&sources, setting).unwrap_or_else(|why| match why {
        Refused::Checker(all) => panic!("{}", nomi_compile::lines(&all)),
        Refused::Builder(gap) => panic!("{}", gap.0),
    });
    let program = Program::load(&made.bytes().unwrap()).unwrap_or_else(|_| panic!("it loads"));
    let written = Arc::new(Mutex::new(Vec::new()));
    let to = written.clone();
    let host = Host {
        output: Some(Box::new(move |_, octets| {
            to.lock().unwrap().extend_from_slice(octets);
        })),
        ..Host::default()
    };
    let mut instance = Instance::start(Shared::new(program), host, true, None);
    let started = instance.finish().map_err(|no| no.why);
    (Loaded { instance, written }, started)
}

fn started(text: &str) -> Loaded {
    let (loaded, started) = load(text);
    assert_eq!(started.as_deref(), Ok("null"));
    loaded
}

const COUNTER: &str = r#"import std::io
import std::json.{FromJson, ToJson}

struct App
    name: String
end

struct Tally
    owner: String
    counts: List<Int>
end

derive ToJson for Tally
derive FromJson for Tally

fn boot(_startup: Startup) -> Result<App, String>
    io.print("booted")
    Ok(App{name: "ada"})
end

fn main()
    io.print("main")
end

once first = forced()

fn forced() -> Int
    io.print("forced")
    40
end

export fn tally(counts: List<Int>) -> Tally
    Tally{owner: App.name, counts: [first, ..counts]}
end

export fn third(t: Tally, by: Int) -> Int
    Iter.sum(t.counts) / must NonZeroInt.option_from(by)
end

export fn shout(text: String)
    io.print(String.uppercase(text))
end

export fn forever(n: Int) -> Int
    forever(n + 1)
end
"#;

/// The boot runs once, what one call forces the next reads, and a call that
/// fails or is stopped leaves the program loaded.
#[test]
fn calls_share_one_world() {
    let mut loaded = started(COUNTER);
    assert_eq!(loaded.printed(), "booted\nmain\n");
    let first = loaded.call("tally", "[[1, 2]]");
    let tally = r#"{"owner":"ada","counts":[40,1,2]}"#;
    assert_eq!(first.as_deref(), Ok(tally));
    assert_eq!(loaded.printed(), "forced\n");
    let args = format!(" [ {tally} , 2 ] ");
    assert_eq!(loaded.call("third", &args).as_deref(), Ok("21"));
    let failed = loaded.call("third", &format!("[{tally}, 0]")).unwrap_err();
    assert!(failed.contains("found nothing"), "{failed}");
    let limit = Some(Duration::from_millis(30));
    let stopped = loaded.limited("forever", "[0]", limit).unwrap_err();
    assert_eq!(stopped.outcome, Outcome::Stopped);
    assert_eq!(loaded.call("shout", r#"["hi"]"#).as_deref(), Ok("null"));
    assert_eq!(
        loaded.call("tally", "[[]]").as_deref(),
        Ok(r#"{"owner":"ada","counts":[40]}"#)
    );
    assert_eq!(loaded.printed(), "HI\n");
}

#[test]
fn a_call_that_cannot_be_made_says_why() {
    let mut loaded = started(COUNTER);
    let third = "third(t: Tally, by: Int) -> Int";
    for (name, args, why) in [
        (
            "nope",
            "[]",
            "no exported function `nope`; the exported functions are forever, shout, tally, third"
                .to_string(),
        ),
        (
            "third",
            "[1]",
            format!("`{third}` takes 2 arguments, and was called with 1"),
        ),
        (
            "shout",
            "[1, 2]",
            "`shout(text: String)` takes 1 argument, and was called with 2".to_string(),
        ),
        (
            "third",
            r#"{"t": 1}"#,
            format!("the arguments to `{third}` must be a JSON array"),
        ),
        (
            "third",
            r#"[{"owner": "x", "counts": []}, "2"]"#,
            format!("argument `by` of `{third}`: expected Int, got string"),
        ),
    ] {
        assert_eq!(loaded.call(name, args), Err(why));
    }
    let exports = loaded.instance.exports();
    let signatures: Vec<_> = exports.iter().map(|x| x.signature.as_str()).collect();
    let tally = "tally(counts: List<Int>) -> Tally";
    let forever = "forever(n: Int) -> Int";
    assert_eq!(signatures, [tally, third, "shout(text: String)", forever]);
}

/// A task that a call starts goes on after it, while nothing is asked.
#[test]
fn a_task_goes_on_between_calls() {
    let mut loaded = started(
        r#"import std::io
import std::duration.Duration
import std::tasks.Task
import std::timer

struct App
    scope: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{scope: Startup.scope(startup)})
end

fn main()
    Unit
end

fn later()
    timer.sleep(Duration.milliseconds(5))
    io.print("later")
end

export fn start()
    _ = Task.spawn(App.scope, later)
    Unit
end
"#,
    );
    assert_eq!(loaded.call("start", "[]").as_deref(), Ok("null"));
    while let Pumped::Idle(Some(time)) = loaded.instance.pump(100) {
        std::thread::sleep(time);
    }
    assert_eq!(loaded.instance.pump(100), Pumped::Idle(None));
    assert_eq!(loaded.printed(), "later\n");
}

/// `main` runs before the first call, and a boot or a `main` that fails is
/// what the start answers, after the boot's cleanup.
#[test]
fn a_start_that_fails_is_its_answer() {
    let boots = |answer: &str| {
        format!(
            "import std::io\n\nstruct App\n    n: Int\nend\n\n\
             fn boot(_startup: Startup) -> Result<App, String>\n    \
             defer io.print(\"cleanup\")\n    {answer}\nend\n\n\
             fn main() -> Result<Unit, String>\n    io.print(\"main\")\n    \
             Err(\"no setup\")\nend\n\nexport fn one() -> Int\n    App.n\nend\n"
        )
    };
    let (loaded, started) = load(&boots("Err(\"no database\")"));
    assert_eq!(started, Err("error: no database".to_string()));
    assert_eq!(loaded.printed(), "cleanup\n");
    let (loaded, started) = load(&boots("Ok(App{n: 1})"));
    assert_eq!(started, Err("error: no setup".to_string()));
    assert_eq!(loaded.printed(), "main\ncleanup\n");
}
