use nomi_image::{
    ArithOp, Ctl, CtlPart, IterDomain, IterOp, MakeKind, ProjKind, SymbolId, Temp, ValShape,
};

use nomi_rt::{Elements, Halt, List, Record, Shared, TypeDesc, Value};

use crate::schedule::Stop;
use crate::testing::{Body, Build, Calls};

/// Functions that programs here pass to an operation.
#[derive(Clone, Copy)]
struct Fns {
    /// Ten times an Int.
    tens: SymbolId,
    /// Whether an Int is less than 3.
    small: SymbolId,
    add: SymbolId,
    /// How two Ints stand.
    order: SymbolId,
    /// The Int after one, as an Option.
    next: SymbolId,
    /// `[n, n]`, seen as a sequence.
    twice: SymbolId,
    /// The sum of two Ints beside their second.
    both: SymbolId,
    /// The Int after one.
    inc: SymbolId,
    /// The sum of two Ints, as an Option.
    step: SymbolId,
    /// `Upto.each_while?`, which gives 1 to a tree's `stop` and says so.
    upto: SymbolId,
    /// The same, with nothing left to do after its first call.
    bare: SymbolId,
    /// Prints "saw n" and answers n.
    saw: SymbolId,
}

fn fns(b: &mut Build) -> Fns {
    let [tens, small, add, order, next, twice, both, inc, step] = [
        "tens", "small", "add", "order", "next", "twice", "both", "inc", "step",
    ]
    .map(|n| b.symbol(n));
    let [upto, bare, go, closed, saw] =
        ["upto", "bare", "go", "closed", "saw"].map(|n| b.symbol(n));
    b.func(tens, 1, false, |f| {
        let ten = f.int(10);
        let n = f.arith(ArithOp::Mul, Temp(1), ten);
        f.ret(n);
    });
    b.func(small, 1, false, |f| {
        let three = f.int(3);
        let small = f.less(Temp(1), three);
        f.ret(small);
    });
    b.func(add, 2, false, |f| {
        let sum = f.arith(ArithOp::Add, Temp(1), Temp(2));
        f.ret(sum);
    });
    b.func(order, 2, false, |f| {
        let order = f.order(Temp(1), Temp(2));
        f.ret(order);
    });
    b.func(inc, 1, false, |f| {
        let one = f.int(1);
        let n = f.arith(ArithOp::Add, Temp(1), one);
        f.ret(n);
    });
    for (sym, params) in [(next, 1), (step, 2)] {
        b.func(sym, params, false, |f| {
            let by = match params {
                1 => f.int(1),
                _ => Temp(2),
            };
            let n = f.arith(ArithOp::Add, Temp(1), by);
            let one = f.list(&[n]);
            let some = f.intrinsic("List.first", &[one]);
            f.ret(some);
        });
    }
    b.func(twice, 1, false, |f| {
        let two = f.list(&[Temp(1), Temp(1)]);
        let seq = f.iter(IterOp::View, IterDomain::List, &[two]);
        f.ret(seq);
    });
    b.func(both, 2, false, |f| {
        let sum = f.arith(ArithOp::Add, Temp(1), Temp(2));
        let both = f.collection(MakeKind::Tuple, &[sum, Temp(2)]);
        f.ret(both);
    });
    b.func(closed, 1, false, |f| {
        note(f, "closed ", Temp(1));
        f.unit();
    });
    // go(n, source, yield)
    b.func(go, 3, false, |f| {
        let (n, source, give) = (Temp(1), Temp(2), Temp(3));
        let stop = f.field(source, "stop");
        let over = f.less(stop, n);
        let more = f.branch(over);
        let yes = f.bool(true);
        f.ret(yes);
        f.otherwise(more);
        let name = f.field(source, "name");
        note_of(f, "gives ", name, n);
        let on = f.indirect(give, &[n]);
        let stopped = f.branch(on);
        let one = f.int(1);
        let after = f.arith(ArithOp::Add, n, one);
        f.tail(go, &[after, source, give]);
        f.otherwise(stopped);
        let no = f.bool(false);
        f.ret(no);
    });
    b.func(upto, 2, false, |f| {
        let name = f.field(Temp(1), "name");
        f.defer(1, false, closed, &[name]);
        let one = f.int(1);
        let done = f.call(go, &[one, Temp(1), Temp(2)]);
        f.ret(done);
    });
    b.func(bare, 2, false, |f| {
        let one = f.int(1);
        f.tail(go, &[one, Temp(1), Temp(2)]);
    });
    b.func(saw, 1, false, |f| {
        note(f, "saw ", Temp(1));
        f.ret(Temp(1));
    });
    Fns {
        tens,
        small,
        add,
        order,
        next,
        twice,
        both,
        inc,
        step,
        upto,
        bare,
        saw,
    }
}

fn note(f: &mut Body<'_>, what: &str, value: Temp) {
    let none = f.text("");
    note_of(f, what, none, value);
}

fn note_of(f: &mut Body<'_>, what: &str, name: Temp, value: Temp) {
    let what = f.text(what);
    let value = f.display(value, &[]);
    let line = f.concat(&[what, name, value]);
    f.intrinsic("io.print", &[line]);
}

impl Fns {
    fn of(self, f: &mut Body<'_>, sym: SymbolId) -> Temp {
        f.function(sym, false, &[])
    }

    /// A source of the user's own type, which gives 1 to `stop`.
    fn walked(self, f: &mut Body<'_>, name: &str, stop: i64) -> Temp {
        self.source(f, name, stop, self.upto)
    }

    fn source(self, f: &mut Body<'_>, name: &str, stop: i64, each: SymbolId) -> Temp {
        let (name, stop) = (f.text(name), f.int(stop));
        let ty = SymbolId(0);
        let source = f.structure(ty, &["name", "stop"], &[name, stop]);
        let each = self.of(f, each);
        f.iter(IterOp::View, IterDomain::UserImpl, &[source, each])
    }
}

/// Runs a program whose first symbol is the type of its user sources.
fn printed(body: impl FnOnce(&mut Body<'_>, Fns)) -> String {
    let mut b = Build::new();
    b.symbol("m.Upto");
    let fns = fns(&mut b);
    b.printed(|f| body(f, fns))
}

fn lines(out: &str) -> Vec<&str> {
    out.lines().collect()
}

fn ints(f: &mut Body<'_>, ns: &[i64]) -> Temp {
    let ns: Vec<Temp> = ns.iter().map(|&n| f.int(n)).collect();
    f.list(&ns)
}

fn view(f: &mut Body<'_>, ns: &[i64]) -> Temp {
    let list = ints(f, ns);
    f.iter(IterOp::View, IterDomain::List, &[list])
}

fn all(f: &mut Body<'_>, seq: Temp) -> Temp {
    f.iter(IterOp::ToList, IterDomain::Seq, &[seq])
}

/// Every operation, over 3, 1, 2 and 4 when it is over a sequence. The match
/// has no other arm, so an operation the image adds has to be given a case.
#[test]
fn every_operation_answers() {
    for &op in IterOp::ALL {
        let mut want = "";
        let out = printed(|f, fns| {
            let xs = view(f, &[3, 1, 2, 4]);
            let [two, three] = [2, 3].map(|n| f.int(n));
            let mut on = |f: &mut Body<'_>, args: &[Temp], says| {
                want = says;
                let over = match args.first() {
                    Some(first) if *first == xs => IterDomain::Seq,
                    _ => IterDomain::Nothing,
                };
                f.iter(op, over, args)
            };
            let mut made = true;
            let answer = match op {
                IterOp::View => {
                    want = "[3, 1, 2, 4]";
                    let list = ints(f, &[3, 1, 2, 4]);
                    f.iter(op, IterDomain::List, &[list])
                }
                IterOp::From => on(f, &[three], "[3, 4, 5, 6, 7]"),
                IterOp::Repeat => on(f, &[three], "[3, 3, 3, 3, 3]"),
                IterOp::Iterate => {
                    let tens = fns.of(f, fns.tens);
                    on(f, &[two, tens], "[2, 20, 200, 2000, 20000]")
                }
                IterOp::Graphemes => {
                    let text = f.text("e\u{301}a\u{1F1EB}\u{1F1F7}\r\n!");
                    want = "[e\u{301}, a, \u{1F1EB}\u{1F1F7}, \r\n, !]";
                    f.iter(op, IterDomain::Nothing, &[text])
                }
                IterOp::Map => {
                    let tens = fns.of(f, fns.tens);
                    on(f, &[xs, tens], "[30, 10, 20, 40]")
                }
                IterOp::Filter => {
                    let small = fns.of(f, fns.small);
                    on(f, &[xs, small], "[1, 2]")
                }
                IterOp::Take => on(f, &[xs, two], "[3, 1]"),
                IterOp::TakeWhile => {
                    let small = fns.of(f, fns.small);
                    on(f, &[xs, small], "[]")
                }
                IterOp::DropWhile => {
                    let small = fns.of(f, fns.small);
                    on(f, &[xs, small], "[3, 1, 2, 4]")
                }
                IterOp::Drop => on(f, &[xs, three], "[4]"),
                IterOp::WithIndex => on(f, &[xs], "[(0, 3), (1, 1), (2, 2), (3, 4)]"),
                IterOp::Cycle => on(f, &[xs], "[3, 1, 2, 4, 3]"),
                IterOp::Concat => on(f, &[xs, xs], "[3, 1, 2, 4, 3]"),
                IterOp::Chunks => on(f, &[xs, three], "[[3, 1, 2], [4]]"),
                IterOp::Windows => on(f, &[xs, three], "[[3, 1, 2], [1, 2, 4]]"),
                IterOp::ChunkBy => {
                    let small = fns.of(f, fns.small);
                    on(f, &[xs, small], "[[3], [1, 2], [4]]")
                }
                IterOp::FlatMap | IterOp::FlatMapList => {
                    let twice = fns.of(f, fns.twice);
                    on(f, &[xs, twice], "[3, 3, 1, 1, 2]")
                }
                IterOp::Zip => on(f, &[xs, xs], "[(3, 3), (1, 1), (2, 2), (4, 4)]"),
                IterOp::Scan => {
                    let add = fns.of(f, fns.add);
                    on(f, &[xs, two, add], "[5, 6, 8, 12]")
                }
                terminal => {
                    made = false;
                    match terminal {
                        IterOp::ToList => on(f, &[xs], "[3, 1, 2, 4]"),
                        IterOp::Count => on(f, &[xs], "4"),
                        IterOp::Last => on(f, &[xs], "Some(4)"),
                        IterOp::ToSet => on(f, &[xs], "Set[3, 1, 2, 4]"),
                        IterOp::ToVector => on(f, &[xs], "Vector[3, 1, 2, 4]"),
                        IterOp::ToMap => {
                            want = "{0 => 3, 1 => 1, 2 => 2, 3 => 4}";
                            let pairs = f.iter(IterOp::WithIndex, IterDomain::Seq, &[xs]);
                            f.iter(op, IterDomain::Seq, &[pairs])
                        }
                        IterOp::GroupBy => {
                            let small = fns.of(f, fns.small);
                            on(f, &[xs, small], "{False => [3, 4], True => [1, 2]}")
                        }
                        IterOp::Reverse => on(f, &[xs], "[4, 2, 1, 3]"),
                        IterOp::Join => {
                            want = "a, b";
                            let texts = ["a", "b", ", "].map(|t| f.text(t));
                            let list = f.list(&texts[..2]);
                            let seq = f.iter(IterOp::View, IterDomain::List, &[list]);
                            f.iter(op, IterDomain::Seq, &[seq, texts[2]])
                        }
                        IterOp::Partition => {
                            let small = fns.of(f, fns.small);
                            on(f, &[xs, small], "([1, 2], [3, 4])")
                        }
                        IterOp::Sort | IterOp::SortWith => {
                            let order = fns.of(f, fns.order);
                            on(f, &[xs, order], "[1, 2, 3, 4]")
                        }
                        IterOp::SortBy => {
                            let [tens, order] = [fns.tens, fns.order].map(|s| fns.of(f, s));
                            on(f, &[xs, tens, order], "[1, 2, 3, 4]")
                        }
                        IterOp::Each => {
                            let saw = fns.of(f, fns.saw);
                            on(f, &[xs, saw], "saw 3\nsaw 1\nsaw 2\nsaw 4\nUnit")
                        }
                        IterOp::Reduce => {
                            let add = fns.of(f, fns.add);
                            on(f, &[xs, two, add], "12")
                        }
                        IterOp::MapReduce => {
                            let both = fns.of(f, fns.both);
                            on(f, &[xs, two, both], "(12, [3, 1, 2, 4])")
                        }
                        IterOp::Empty => on(f, &[xs], "False"),
                        IterOp::First => on(f, &[xs], "Some(3)"),
                        IterOp::Get => on(f, &[xs, two], "Some(2)"),
                        IterOp::Any => {
                            let small = fns.of(f, fns.small);
                            on(f, &[xs, small], "True")
                        }
                        IterOp::All => {
                            let small = fns.of(f, fns.small);
                            on(f, &[xs, small], "False")
                        }
                        IterOp::Find => {
                            let small = fns.of(f, fns.small);
                            on(f, &[xs, small], "Some(1)")
                        }
                        IterOp::EachWhile => {
                            let small = fns.of(f, fns.small);
                            on(f, &[xs, small], "False")
                        }
                        IterOp::KnownCount => on(f, &[xs], "Some(4)"),
                        IterOp::Infinite => on(f, &[xs], "False"),
                        other => unreachable!("{other:?} makes a sequence"),
                    }
                }
            };
            let answer = match made {
                true => {
                    let five = f.int(5);
                    let some = f.iter(IterOp::Take, IterDomain::Seq, &[answer, five]);
                    all(f, some)
                }
                false => answer,
            };
            f.show(answer);
        });
        assert_eq!(out, format!("{want}\n"), "{op:?}");
    }
}

#[test]
fn every_domain_is_walked() {
    for &over in IterDomain::ALL {
        let mut want = "";
        let out = printed(|f, fns| {
            let mut args = Vec::new();
            want = match over {
                // A constructor has no source, and a sequence needs no view.
                IterDomain::Nothing | IterDomain::Seq => return,
                IterDomain::List => {
                    args.push(ints(f, &[1, 2]));
                    "[1, 2]"
                }
                IterDomain::EmptyList => {
                    args.push(ints(f, &[]));
                    "[]"
                }
                IterDomain::Vector => {
                    let ns = [1, 2].map(|n| f.int(n));
                    args.push(f.collection(MakeKind::Vector, &ns));
                    "[1, 2]"
                }
                IterDomain::Map => {
                    let ns = [1, 2, 3, 4].map(|n| f.int(n));
                    args.push(f.collection(MakeKind::Map, &ns));
                    "[(1, 2), (3, 4)]"
                }
                IterDomain::Set => {
                    let ns = [2, 1, 2].map(|n| f.int(n));
                    args.push(f.collection(MakeKind::Set, &ns));
                    "[2, 1]"
                }
                IterDomain::Bytes => {
                    let text = f.text("AB");
                    args.push(f.intrinsic("strings.String.to_bytes", &[text]));
                    "[65, 66]"
                }
                IterDomain::Range => {
                    let ends = [2, 4].map(|n| f.int(n));
                    args.push(f.range(ends[0], ends[1], true));
                    args.extend([fns.order, fns.next].map(|s| fns.of(f, s)));
                    "[2, 3, 4]"
                }
                IterDomain::IntRange => {
                    let ends = [2, 4].map(|n| f.int(n));
                    args.push(f.range(ends[0], ends[1], false));
                    "[2, 3]"
                }
                IterDomain::CodepointRange => {
                    let ends = [0xD7FF, 0xE000].map(|n| {
                        let n = f.int(n);
                        f.structure(SymbolId(0), &["code"], &[n])
                    });
                    args.push(f.range(ends[0], ends[1], true));
                    "[Upto{code: 55295}, Upto{code: 57344}]"
                }
                IterDomain::UserImpl => {
                    let (name, stop) = (f.text("a"), f.int(2));
                    args.push(f.structure(SymbolId(0), &["name", "stop"], &[name, stop]));
                    args.push(fns.of(f, fns.upto));
                    "gives a1\ngives a2\nclosed a\n[1, 2]"
                }
            };
            let seq = f.iter(IterOp::View, over, &args);
            let items = all(f, seq);
            f.show(items);
        });
        let end = if want.is_empty() { "" } else { "\n" };
        assert_eq!(out, format!("{want}{end}"), "{over:?}");
    }
}

/// Each kind of loop asks for no element after the one it ends at, and the
/// walk it leaves runs what it deferred before the loop answers.
#[test]
fn a_loop_that_ends_early_ends_its_walk() {
    let ends = [
        (IterOp::First, "Some(1)", 1),
        (IterOp::Empty, "False", 1),
        (IterOp::Get, "Some(3)", 3),
        (IterOp::Any, "True", 1),
        (IterOp::All, "False", 3),
        (IterOp::Find, "Some(1)", 1),
        (IterOp::EachWhile, "False", 3),
        (IterOp::Take, "[1, 2]", 2),
        (IterOp::TakeWhile, "[1, 2]", 3),
        (IterOp::Zip, "[(1, 1), (2, 2)]", 3),
    ];
    for each in [true, false] {
        for (op, answer, gives) in ends {
            let out = printed(|f, fns| {
                let each = if each { fns.upto } else { fns.bare };
                let xs = fns.source(f, "a", 9, each);
                let small = fns.of(f, fns.small);
                let other = view(f, &[1, 2]);
                let two = f.int(2);
                let args: &[Temp] = match op {
                    IterOp::First | IterOp::Empty => &[xs],
                    IterOp::Get | IterOp::Take => &[xs, two],
                    IterOp::Zip => &[xs, other],
                    _ => &[xs, small],
                };
                let mut answer = f.iter(op, IterDomain::Seq, args);
                if matches!(op, IterOp::Take | IterOp::TakeWhile | IterOp::Zip) {
                    answer = all(f, answer);
                }
                f.show(answer);
            });
            let mut want: Vec<String> = (1..=gives).map(|n| format!("gives a{n}")).collect();
            if each {
                want.push("closed a".to_owned());
            }
            want.push(answer.to_owned());
            assert_eq!(lines(&out), want, "{op:?}");
        }
    }
}

/// `break`, `break v` and `continue` in the functions that take them.
#[test]
fn a_callback_ends_an_iteration_or_leaves_its_element_out() {
    let mut b = Build::new();
    b.symbol("m.Upto");
    let fns = fns(&mut b);
    // One of one parameter, and one of a state and an element, which leave 2
    // out and end at 4, with a value when `valued` is set.
    let mut ending = |name: &str, params: u32, valued: bool| {
        let sym = b.symbol(name);
        b.func(sym, params, false, |f| {
            let item = Temp(params);
            for (n, ctl) in [(2, Ctl::Skip), (4, Ctl::Stop)] {
                let n = f.int(n);
                let here = f.equal(ValShape::Int, item, n);
                let more = f.branch(here);
                match (ctl, valued) {
                    (Ctl::Stop, true) => {
                        let last = f.int(100);
                        f.answer(Ctl::EmitStop, Some(last));
                    }
                    (ctl, _) => f.answer(ctl, None),
                }
                f.otherwise(more);
            }
            let sum = match params {
                1 => item,
                _ => f.arith(ArithOp::Add, Temp(1), item),
            };
            f.ret(sum);
        });
        sym
    };
    let plain = [ending("one", 1, false), ending("two", 2, false)];
    let valued = [ending("one_v", 1, true), ending("two_v", 2, true)];
    let out = b.printed(|f| {
        for pair in [plain, valued] {
            let [one, two] = pair.map(|s| fns.of(f, s));
            let zero = f.int(0);
            for (op, args) in [
                (IterOp::Map, vec![one]),
                (IterOp::Scan, vec![zero, two]),
                (IterOp::Reduce, vec![zero, two]),
                (IterOp::Each, vec![one]),
            ] {
                let xs = fns.source(f, "", 6, fns.bare);
                let args = [vec![xs], args].concat();
                let mut answer = f.signaled(op, &args);
                if matches!(op, IterOp::Map | IterOp::Scan) {
                    answer = all(f, answer);
                }
                f.show(answer);
            }
        }
    });
    let answers: Vec<&str> = out.lines().filter(|l| !l.starts_with("gives")).collect();
    let want = [
        "[1, 3]",
        "[1, 4]",
        "4",
        "Unit",
        "[1, 3, 100]",
        "[1, 4, 100]",
        "100",
        "Unit",
    ];
    assert_eq!(answers, want);
    assert_eq!(out.matches("gives 4").count(), 8);
    assert!(!out.contains("gives 5"), "{out}");
}

/// So do `Map.map_values` and `Map.map_keys`.
#[test]
fn a_callback_ends_a_map_or_leaves_its_entry_out() {
    for (ctl, values, keys) in [
        (Ctl::Stop, "{1 => 1}", "{1 => 1}"),
        (Ctl::EmitStop, "{1 => 1, 3 => 100}", "{1 => 1, 100 => 3}"),
    ] {
        let mut b = Build::new();
        let ends = b.symbol("ends");
        b.func(ends, 1, false, |f| {
            for (n, ctl) in [(2, Ctl::Skip), (3, ctl)] {
                let n = f.int(n);
                let here = f.equal(ValShape::Int, Temp(1), n);
                let more = f.branch(here);
                let last = (ctl == Ctl::EmitStop).then(|| f.int(100));
                f.answer(ctl, last);
                f.otherwise(more);
            }
            f.ret(Temp(1));
        });
        let out = b.printed(|f| {
            let entries = [1, 1, 2, 2, 3, 3, 4, 4].map(|n| f.int(n));
            let map = f.collection(MakeKind::Map, &entries);
            let ends = f.function(ends, false, &[]);
            for name in ["Map.map_values", "Map.map_keys"] {
                let mapped = f.intrinsic(name, &[map, ends]);
                f.show(mapped);
            }
        });
        assert_eq!(lines(&out), [values, keys], "{ctl:?}");
    }
}

#[test]
fn a_functions_answer_is_read_in_its_parts() {
    let mut b = Build::new();
    let answers = [Ctl::None, Ctl::Skip, Ctl::Stop, Ctl::EmitStop].map(|ctl| {
        let sym = b.symbol("answers");
        b.func(sym, 0, false, |f| {
            let seven = f.int(7);
            let valued = matches!(ctl, Ctl::None | Ctl::EmitStop);
            f.answer(ctl, valued.then_some(seven));
        });
        (ctl, sym)
    });
    let out = b.printed(|f| {
        for (ctl, sym) in answers {
            let answer = f.call(sym, &[]);
            let code = f.part(answer, CtlPart::Code);
            f.show(code);
            if matches!(ctl, Ctl::None | Ctl::EmitStop) {
                let value = f.part(answer, CtlPart::Value);
                f.show(value);
            }
        }
    });
    let code = |ctl: Ctl| (ctl as i64).to_string();
    let want = [
        code(Ctl::None),
        "7".to_owned(),
        code(Ctl::Skip),
        code(Ctl::Stop),
        code(Ctl::EmitStop),
        "7".to_owned(),
    ];
    assert_eq!(lines(&out), want);
}

#[test]
fn a_zip_of_two_walks_takes_them_in_turn() {
    let zipped = |left, right| {
        printed(|f, fns| {
            let sides = [("a", left), ("b", right)].map(|(name, n)| fns.walked(f, name, n));
            let zip = f.iter(IterOp::Zip, IterDomain::Seq, &sides);
            let pairs = all(f, zip);
            f.show(pairs);
        })
    };
    let want = [
        "gives a1",
        "gives b1",
        "gives a2",
        "gives b2",
        "gives a3",
        "closed b",
        "closed a",
        "[(1, 1), (2, 2)]",
    ];
    assert_eq!(lines(&zipped(5, 2)), want);
    // The right side is told to stop at the element it stands at.
    let want = ["gives a1", "gives b1", "closed a", "closed b", "[(1, 1)]"];
    assert_eq!(lines(&zipped(1, 5)), want);
}

/// The fault leaves through the walks that wait, which run what they
/// deferred, and keeps the line where it was made.
#[test]
fn a_callback_that_fails_ends_the_walks() {
    let mut b = Build::new();
    b.symbol("m.Upto");
    let fns = fns(&mut b);
    let fails = b.symbol("fails");
    b.func(fails, 1, false, |f| {
        f.line = 41;
        f.unreachable("no more");
        f.unit();
    });
    let out = b.printed(|f| {
        f.line = 7;
        let sides = ["a", "b"].map(|name| fns.walked(f, name, 5));
        let zip = f.iter(IterOp::Zip, IterDomain::Seq, &sides);
        let fails = fns.of(f, fails);
        f.iter(IterOp::Each, IterDomain::Seq, &[zip, fails]);
    });
    let want = [
        "gives a1",
        "gives b1",
        "closed a",
        "closed b",
        "line 41: unreachable: no more",
    ];
    assert_eq!(lines(&out), want);
}

/// A flat_map's inner walk ends before the walk it is over.
#[test]
fn walks_inside_walks_end_from_the_inside() {
    let mut b = Build::new();
    b.symbol("m.Upto");
    let fns = fns(&mut b);
    let inner = b.symbol("inner");
    b.func(inner, 1, false, |f| {
        let seq = fns.walked(f, "in", 2);
        f.ret(seq);
    });
    let out = b.printed(|f| {
        let (outer, inner) = (fns.walked(f, "out", 3), fns.of(f, inner));
        let flat = f.iter(IterOp::FlatMap, IterDomain::Seq, &[outer, inner]);
        let three = f.int(3);
        let some = f.iter(IterOp::Take, IterDomain::Seq, &[flat, three]);
        let items = all(f, some);
        f.show(items);
    });
    let want = [
        "gives out1",
        "gives in1",
        "gives in2",
        "closed in",
        "gives out2",
        "gives in1",
        "closed in",
        "closed out",
        "[1, 2, 1]",
    ];
    assert_eq!(lines(&out), want);
}

#[test]
fn a_run_with_no_end_is_refused_by_the_name_it_was_called_by() {
    let refused = |op, stdlib: bool| {
        let mut b = Build::new();
        b.symbol("m.Upto");
        let method = b.method("List<Int>", "Iter", "gather");
        b.func(method, 1, stdlib, |f| {
            let items = f.iter(op, IterDomain::Seq, &[Temp(1)]);
            f.ret(items);
        });
        b.printed(|f| {
            f.line = 3;
            let one = f.int(1);
            let endless = f.iter(IterOp::From, IterDomain::Nothing, &[one]);
            f.call(method, &[endless]);
        })
    };
    let want = |name: &str, line| {
        format!(
            "line {line}: `{name}` of an infinite iterator (`Iter.from`) never finishes; \
             limit it with `Iter.take` or `Iter.take_while`"
        )
    };
    assert_eq!(refused(IterOp::ToList, false), want("Iter.to_list", 1));
    assert_eq!(refused(IterOp::ToList, true), want("List.gather", 3));
    assert_eq!(refused(IterOp::Count, false), want("Iter.count", 1));
}

#[test]
fn a_sequence_says_what_it_knows_of_itself() {
    let out = printed(|f, fns| {
        let (one, two) = (f.int(1), f.int(2));
        let from = f.iter(IterOp::From, IterDomain::Nothing, &[one]);
        let xs = view(f, &[5, 6, 7]);
        let none = view(f, &[]);
        let tens = fns.of(f, fns.tens);
        let seqs = [
            xs,
            from,
            f.iter(IterOp::Take, IterDomain::Seq, &[from, two]),
            f.iter(IterOp::Take, IterDomain::Seq, &[xs, two]),
            f.iter(IterOp::Map, IterDomain::Seq, &[from, tens]),
            f.iter(IterOp::Zip, IterDomain::Seq, &[from, xs]),
            f.iter(IterOp::Zip, IterDomain::Seq, &[from, from]),
            f.iter(IterOp::Concat, IterDomain::Seq, &[xs, from]),
            f.iter(IterOp::Cycle, IterDomain::Seq, &[xs]),
            f.iter(IterOp::Cycle, IterDomain::Seq, &[none]),
        ];
        for seq in seqs {
            let says = [IterOp::Infinite, IterOp::KnownCount]
                .map(|op| f.iter(op, IterDomain::Seq, &[seq]));
            let says = f.collection(MakeKind::Tuple, &says);
            f.show(says);
        }
    });
    let want = [
        "(False, Some(3))",
        "(True, None)",
        "(False, Some(2))",
        "(False, Some(2))",
        "(True, None)",
        "(False, None)",
        "(True, None)",
        "(True, None)",
        "(True, None)",
        "(False, None)",
    ];
    assert_eq!(lines(&out), want);
}

#[test]
fn a_range_is_walked_by_steps() {
    let out = printed(|f, fns| {
        let [order, step] = [fns.order, fns.step].map(|s| fns.of(f, s));
        for (start, stop, by, inclusive) in [
            (1, 8, 3, false),
            (1, 7, 3, true),
            (1, 7, 3, false),
            (7, 1, -3, true),
            (7, 1, 3, true),
        ] {
            let [start, stop, by] = [start, stop, by].map(|n| f.int(n));
            let range = f.range(start, stop, inclusive);
            let steps = f.intrinsic("Range.step_by", &[range, by, order, step]);
            let items = all(f, steps);
            f.show(items);
        }
    });
    let want = ["[1, 4, 7]", "[1, 4, 7]", "[1, 4]", "[7, 4, 1]", "[]"];
    assert_eq!(lines(&out), want);
}

/// A callback of one join makes another, and a short text comes after a long
/// one.
#[test]
fn joins_keep_their_texts_apart() {
    let mut b = Build::new();
    let inner = b.symbol("inner");
    let join = |f: &mut Body<'_>, seq: Temp, separator: &str| {
        let separator = f.text(separator);
        f.iter(IterOp::Join, IterDomain::Seq, &[seq, separator])
    };
    b.func(inner, 1, false, |f| {
        let texts = f.list(&[Temp(1), Temp(1), Temp(1)]);
        let texts = f.iter(IterOp::View, IterDomain::List, &[texts]);
        let joined = join(f, texts, "-");
        f.ret(joined);
    });
    let long = "long".repeat(100);
    let out = b.printed(|f| {
        let texts = [&*long, "a", "", "bc"].map(|text| f.text(text));
        for texts in [&texts[..], &texts[1..], &texts[1..2], &[]] {
            let texts = f.list(texts);
            let texts = f.iter(IterOp::View, IterDomain::List, &[texts]);
            let inner = f.function(inner, false, &[]);
            let texts = f.iter(IterOp::Map, IterDomain::Seq, &[texts, inner]);
            let joined = join(f, texts, "+");
            f.show(joined);
        }
    });
    let all = format!("{long}-{long}-{long}+a-a-a+--+bc-bc-bc");
    assert_eq!(lines(&out), [&*all, "a-a-a+--+bc-bc-bc", "a-a-a", ""]);
}

/// Equal elements keep their order both ways.
#[test]
fn a_sort_is_stable() {
    let mut b = Build::new();
    let [ones, order] = ["ones", "order"].map(|n| b.symbol(n));
    b.func(ones, 1, false, |f| {
        let first = f.proj(ProjKind::Slot, Temp(1), "", 0);
        f.ret(first);
    });
    b.func(order, 2, false, |f| {
        let order = f.order(Temp(1), Temp(2));
        f.ret(order);
    });
    let out = b.printed(|f| {
        let pairs = [(2, 1), (1, 2), (2, 3), (1, 4), (0, 5)].map(|(key, n)| {
            let pair = [key, n].map(|n| f.int(n));
            f.collection(MakeKind::Tuple, &pair)
        });
        let list = f.list(&pairs);
        let seq = f.iter(IterOp::View, IterDomain::List, &[list]);
        let [ones, order] = [ones, order].map(|s| f.function(s, false, &[]));
        let sorted = f.iter(IterOp::SortBy, IterDomain::Seq, &[seq, ones, order]);
        f.show(sorted);
    });
    assert_eq!(out, "[(0, 5), (1, 2), (1, 4), (2, 1), (2, 3)]\n");
}

/// A sequence is walked anew each time it is run.
#[test]
fn a_sequence_can_be_run_again() {
    let out = printed(|f, fns| {
        let xs = fns.source(f, "", 2, fns.bare);
        let inc = fns.of(f, fns.inc);
        let mapped = f.iter(IterOp::Map, IterDomain::Seq, &[xs, inc]);
        for _ in 0..2 {
            let items = all(f, mapped);
            f.show(items);
        }
    });
    let once = ["gives 1", "gives 2", "[2, 3]"];
    assert_eq!(lines(&out), [once, once].concat());
}

/// Has a function change the field of each record in a List or a Vector, 1, to
/// 2. Answers how many of the records that come out are those that went in, and
/// the field of the first that went in when the test holds the collection too.
fn changed(op: IterOp, over: IterDomain, held: bool) -> (usize, Option<i64>) {
    let folds = op == IterOp::MapReduce;
    let mut b = Build::new();
    let [change, start] = ["change", "start"].map(|n| b.symbol(n));
    b.func(change, if folds { 2 } else { 1 }, false, |f| {
        let item = Temp(if folds { 2 } else { 1 });
        let two = f.int(2);
        let changed = f.update(item, &["n"], &[two]);
        let answer = match folds {
            true => f.collection(MakeKind::Tuple, &[Temp(1), changed]),
            false => changed,
        };
        f.ret(answer);
    });
    let start = b.func(start, 1, false, |f| {
        let change = f.named(change);
        let seq = f.iter(IterOp::View, over, &[Temp(1)]);
        let items = if folds {
            let state = f.int(0);
            let both = f.iter(op, IterDomain::Seq, &[seq, state, change]);
            f.proj(ProjKind::Slot, both, "", 1)
        } else {
            let seq = f.iter(op, IterDomain::Seq, &[seq, change]);
            all(f, seq)
        };
        f.ret(items);
    });
    let program = b.program();

    let desc = Shared::new(TypeDesc::anonymous(vec!["n".into()]));
    let one = || Value::Int(1i64.into());
    let items = [(); 3].map(|()| Record::new(desc.clone(), [one()]).unwrap());
    let places = |items: &List| -> Vec<*const Value> {
        let fields = items.iter().map(|item| item.as_record().unwrap().fields());
        fields.map(<[Value]>::as_ptr).collect()
    };
    let before = places(&List::onto(items.clone(), List::EMPTY));
    let items = match over {
        IterDomain::Vector => Value::Vector(Vec::from(items).into()),
        _ => Value::List(List::onto(items, List::EMPTY)),
    };
    let holds = held.then(|| items.clone());
    let args = vec![items];
    let answer = Calls::new(&program, 1_000).call(start, args).unwrap();
    let Value::List(items) = answer else {
        panic!("{answer:?}");
    };
    let after = places(&items);
    let same = after.iter().zip(&before).filter(|(a, b)| a == b);
    let first = |items: Value| match Elements::of(items).ok()?.next()?.as_record()?.fields() {
        [Value::Int(n)] => n.as_i64(),
        _ => None,
    };
    assert_eq!(first(Value::List(items)), Some(2));
    (same.count(), holds.and_then(first))
}

#[test]
fn a_function_changes_an_element_that_nothing_else_holds_in_place() {
    for op in [IterOp::Map, IterOp::MapReduce] {
        for over in [IterDomain::List, IterDomain::Vector] {
            assert_eq!(changed(op, over, false), (3, None), "{op:?} {over:?}");
            assert_eq!(changed(op, over, true), (0, Some(1)), "{op:?} {over:?}");
        }
    }
}

/// Each walk is driven by one inside the next, so what waits at an element
/// is as deep as the walks are. Neither ending them nor freeing them takes
/// Rust stack for each.
#[test]
fn walks_nest_in_the_machines_data() {
    const DEEP: i64 = 10_000;
    for ends in ["", "a fault", "no such host"] {
        let mut b = Build::new();
        let [nest, each, halts, start] = ["m.Nest", "each", "halts", "start"].map(|n| b.symbol(n));
        let source = move |f: &mut Body<'_>, depth: Temp| {
            let source = f.structure(nest, &["depth"], &[depth]);
            let each = f.named(each);
            f.iter(IterOp::View, IterDomain::UserImpl, &[source, each])
        };
        b.func(each, 2, false, |f| {
            let depth = f.field(Temp(1), "depth");
            let zero = f.int(0);
            let last = f.equal(ValShape::Int, depth, zero);
            let more = f.branch(last);
            let on = f.indirect(Temp(2), &[depth]);
            f.ret(on);
            f.otherwise(more);
            let one = f.int(1);
            let less = f.arith(ArithOp::Sub, depth, one);
            let inner = source(f, less);
            let on = f.iter(IterOp::EachWhile, IterDomain::Seq, &[inner, Temp(2)]);
            f.ret(on);
        });
        b.func(halts, 1, false, |f| {
            match ends {
                "" => {}
                "a fault" => {
                    f.unreachable(ends);
                }
                _ => {
                    f.intrinsic(ends, &[]);
                }
            }
            f.ret(Temp(1));
        });
        let start = b.func(start, 0, false, |f| {
            let deep = f.int(DEEP);
            let deep = source(f, deep);
            let halts = f.function(halts, false, &[]);
            let mapped = f.iter(IterOp::Map, IterDomain::Seq, &[deep, halts]);
            let first = f.iter(IterOp::First, IterDomain::Seq, &[mapped]);
            let shown = f.display(first, &[]);
            f.ret(shown);
        });
        let program = b.program();
        let came = match Calls::new(&program, 1_000_000).call(start, Vec::new()) {
            Ok(value) => value.as_str().map(|s| s.to_string()).unwrap(),
            Err(Stop::Halt(Halt::Fault(fault))) => fault.to_string(),
            Err(Stop::Halt(Halt::Unsupported(what))) => what,
            Err(other) => panic!("{other:?}"),
        };
        let want = match ends {
            "" => "Some(0)",
            "a fault" => "line 1: unreachable: a fault",
            _ => "host no such host",
        };
        assert_eq!(came, want);
    }
}
