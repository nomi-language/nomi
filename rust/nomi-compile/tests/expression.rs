//! Expressions compiled for a frame of a program and called where it stands.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nomi_check::arena::FileId;
use nomi_check::source::Sources;
use nomi_compile::expression::{compile, Expression, Place};
use nomi_compile::Setting;
use nomi_effects::Evaluation;
use nomi_vm::{
    Clock, DebugSession, Debugged, Debuggee, Debugger, Evaluator, Host, Program, Reason, Resume,
    Standing, Stop, Stopped, Typed, Variable,
};

const MAIN: &str = r#"import std::io
import shapes

struct App
    limit: Int
end

subtype Percent Int
    when fn n -> n <= 100
end

once base: Int = first()

once later: Int = 40

fn first() -> Int
    io.print("computing")
    30
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{limit: 3})
end

fn norm(p: shapes.Point) -> Int
    p.x * p.x + p.y * p.y
end

fn spin(n: Int) -> Int
    spin(n + 1)
end

fn identity<T>(value: T) -> T
    value
end

fn main()
    p = shapes.make(3)
    add = fn n: Int -> n + p.x
    xs = [1, 2, 3]
    span = shapes.Span{low: 1, high: 9}
    io.print("${base}")
    with App.limit = 10
    total = xs |> Iter.map(add) |> Iter.sum()
    io.print("${total} ${later + span.low + shapes.whole().low}")
end
"#;

const SHAPES: &str = r#"pub struct Point
    x: Int
    y: Int
end

pub struct Other
    n: Int
end

pub struct Span
    low: Int
    high: Int

    when fn span -> span.low <= span.high
end

pub fn whole() -> Span
    Span{low: 0, high: 9}
end

pub fn make(n: Int) -> Point
    Point{x: n, y: n + 1}
end

pub fn other(n: Int) -> Other
    Other{n:}
end
"#;

struct Debugging {
    sources: Sources,
    names: BTreeMap<FileId, String>,
    main: FileId,
    debugger: Debugger,
    session: DebugSession,
    printed: Arc<Mutex<Vec<u8>>>,
}

fn debugging(line: i32) -> Debugging {
    let mut sources = nomi_compile::std::shared().expect("std parses").clone();
    let main = sources.add("", "main", MAIN).expect("it parses");
    let shapes = sources.add("", "shapes", SHAPES).expect("it parses");
    sources.entry = Some(main);
    let names = [(main, "main.nomi"), (shapes, "shapes.nomi")];
    let names = BTreeMap::from(names.map(|(file, name)| (file, name.to_string())));
    let made = nomi_compile::compile(&sources, setting(&names));
    let made = made.unwrap_or_else(|why| match why {
        nomi_compile::Refused::Checker(all) => panic!("{}", nomi_compile::lines(&all)),
        nomi_compile::Refused::Builder(gap) => panic!("{}", gap.0),
    });
    let program = Program::load(&made.bytes().expect("it is an image")).expect("it links");
    let debugger = Debugger::new(program);
    let set = debugger.set_breakpoints("main.nomi", vec![line.into()]);
    assert_eq!(set, [Some(line)]);
    let printed = Arc::new(Mutex::new(Vec::new()));
    let to = printed.clone();
    let host = Host {
        output: Some(Box::new(move |_, octets: &[u8]| {
            to.lock().unwrap().extend_from_slice(octets)
        })),
        ..Host::default()
    };
    let session = DebugSession::start(&debugger, Debuggee::Main, u64::MAX, Clock::Moved(0), host);
    Debugging {
        sources,
        names,
        main,
        debugger,
        session,
        printed,
    }
}

fn setting(names: &BTreeMap<FileId, String>) -> Setting<'_> {
    Setting {
        names,
        paths: names,
        root: "",
        manifest: None,
    }
}

/// The line of `MAIN` that starts with `text`, but for its spaces.
fn line(text: &str) -> i32 {
    let mut lines = MAIN.lines();
    lines
        .position(|x| x.trim_start().starts_with(text))
        .unwrap() as i32
        + 1
}

impl Debugging {
    fn stop(&mut self) -> Stop {
        loop {
            match self.session.pump(10_000) {
                Debugged::Stopped(stop) => return stop,
                Debugged::Ran(nomi_vm::Pumped::Quota) => {}
                Debugged::Ran(ran) => panic!("{ran:?}"),
            }
        }
    }

    fn printed(&self) -> String {
        String::from_utf8(self.printed.lock().unwrap().clone()).unwrap()
    }

    fn at(&self, stop: &Stop) -> (Vec<Variable>, Standing) {
        let top = self.session.stack(stop.thread).remove(0);
        let standing = self.session.standing(top.id).unwrap();
        (self.session.variables(top.id), standing)
    }

    /// The expression's type and value, or why it has none. One that ends
    /// with `// allowed` may have effects.
    fn value(&self, stop: &Stop, text: &str) -> Result<(String, String), String> {
        self.value_in(Place::File(self.main), stop, text)
    }

    fn value_in(
        &self,
        place: Place<'_>,
        stop: &Stop,
        text: &str,
    ) -> Result<(String, String), String> {
        let (names, standing) = self.at(stop);
        let of_text = text.strip_suffix(" // allowed");
        let (text, allowed) = (of_text.unwrap_or(text), of_text.is_some());
        let typed = names.iter().map(|x| Typed {
            name: x.name.clone(),
            ty: x.ty.clone(),
        });
        let typed: Vec<Typed> = typed.collect();
        let setting = setting(&self.names);
        let (of, image) = compile(&self.sources, setting, place, &typed, text)?;
        let refusal = Evaluation::of(&image, &[of.func]).refusal();
        if let Some(why) = refusal.filter(|_| !allowed) {
            return Err(Expression::named(&why));
        }
        let evaluator = Evaluator::of_debugged(&self.debugger, image, 1_000_000).unwrap();
        let find = |name: &String| &names.iter().find(|x| x.name == *name).unwrap().value;
        let args: Vec<_> = of.params.iter().map(find).collect();
        let limit = Duration::from_secs(60);
        match evaluator.call_at(&standing, of.func, &args, limit) {
            Ok(value) => Ok((of.ty, value.text())),
            Err(Stopped::Failed(why)) => Err(of.failure(&why).to_string()),
            Err(why) => Err(format!("{why:?}")),
        }
    }
}

#[test]
fn an_expression_reads_what_the_frame_does() {
    let mut d = debugging(line("total ="));
    let stop = d.stop();
    assert_eq!(d.printed(), "computing\n30\n");
    let has = |text: &str, ty: &str, value: &str| {
        let want = Ok((ty.to_string(), value.to_string()));
        assert_eq!(d.value(&stop, text), want, "{text}");
    };
    has("p.x + 1", "Int", "4");
    has("norm(p) + Iter.count(xs)", "Int", "28");
    has("norm(p) > 20", "Bool", "True");
    // A type that the file names only through its module.
    has("p", "Point", "Point{x: 3, y: 4}");
    has("shapes.other(7)", "Other", "Other{n: 7}");
    // A function of the program's that the frame holds, and a new one.
    has("add(10)", "Int", "13");
    has(
        "xs |> Iter.map(fn x -> add(x) * 10) |> Iter.to_list()",
        "List<Int>",
        "[40, 50, 60]",
    );
    // What nothing in the program is called with.
    has("identity(\"a\")", "String", "\"a\"");
    has("Percent(40)", "Percent", "40");
    // A literal with a check, which stands before those of the other file.
    has("shapes.Span{low: 2, high: 5}.high - span.low", "Int", "4");
    // The app fields of the frame, and not those of the boot.
    has("App.limit", "Int", "10");
    // A binding that the program has computed, which prints no more, and one
    // that it has not.
    has("base + later // allowed", "Int", "70");
    assert_eq!(d.printed(), "computing\n30\n");
}

/// It is in a file of its own, which imports the types of the names.
#[test]
fn a_frame_in_std_has_what_the_prelude_has() {
    let mut d = debugging(line("total ="));
    let stop = d.stop();
    let value = |text| d.value_in(Place::Std("std/iter"), &stop, text);
    let sum = value("p.x + Iter.sum(xs)");
    assert_eq!(sum, Ok(("Int".into(), "9".into())));
    assert_eq!(value("norm(p)"), Err("undefined variable 'norm'".into()));
}

#[test]
fn an_expression_leaves_the_program_as_it_was() {
    let mut d = debugging(line("total ="));
    let stop = d.stop();
    let count = |d: &Debugging| d.value(&stop, "later + Iter.count(xs)");
    assert_eq!(count(&d), Ok(("Int".into(), "43".into())));
    assert_eq!(d.session.step_back(stop.thread), Ok(()));
    let back = d.stop();
    assert_eq!(
        (back.reason, back.pos.line),
        (Reason::Step, line("with App"))
    );
    assert_eq!(
        d.value(&back, "App.limit + p.y"),
        Ok(("Int".into(), "7".into()))
    );
    assert!(d.session.go_on(Resume::Over(back.thread)));
    let again = d.stop();
    assert_eq!(
        (again.reason, again.pos.line),
        (Reason::Breakpoint, stop.pos.line)
    );
    assert_eq!(count(&d), Ok(("Int".into(), "43".into())));
    assert!(d.session.go_on(Resume::Continue));
    while !matches!(d.session.pump(10_000), Debugged::Ran(nomi_vm::Pumped::Over)) {}
    assert_eq!(d.printed(), "computing\n30\n15 41\n");
}

#[test]
fn what_has_no_value_says_why() {
    let mut d = debugging(line("total ="));
    let stop = d.stop();
    let why = |text: &str| d.value(&stop, text).unwrap_err();
    assert_eq!(why(" "), "there is no expression to evaluate");
    assert_eq!(why("nosuch + 1"), "undefined variable 'nosuch'");
    assert_eq!(why("shapes.Span{low: 5, high: 2}").lines().count(), 1);
    assert_eq!(why("spin(0)"), "OverBudget");
    assert_eq!(why("Percent(400)").lines().count(), 1);
    let failed = why("p.x / must NonZeroInt.option_from(p.x - 3)");
    assert_eq!(failed, "`NonZeroInt.option_from(p.x - 3)` found nothing");
    assert!(why("io.print(\"a\")").contains("the expression calls io.print"));
    assert_eq!(d.printed(), "computing\n30\n");
    let printed = d.value(&stop, "io.print(\"a\") // allowed");
    assert_eq!(printed, Ok(("Unit".into(), "Unit".into())));
    assert_eq!(d.printed(), "computing\n30\na\n");
}
