//! The templates of the programs, which `programs` describes.

/// A value of each type with nothing else in it.
pub const LEAVES: &[(&str, &str)] = &[
    ("Int", "«m»"),
    ("Int", "1«m»"),
    ("String", "\"«~~a~bc~xyz»\""),
    ("Bool", "«~True~False»"),
    ("Float", "«m».5"),
    ("Meters", "Meters(«m»)"),
    ("Shape", "Shape.«~Dot~Circle(«m»)~Square(«m»)»"),
    ("List<U>", "[«U»]"),
    ("Option<U>", "Some(«U»)"),
    ("Result<U>", "ok(«U»)"),
    ("Result<U>", "Ok<«:U», String>(«U»)"),
    ("Tuple<U, W>", "(«U», «W»)"),
    ("Box<U>", "Box{v: «U»}"),
    ("Opt<U>", "Opt.Has(«U»)"),
    ("Fn<U, T>", "fn y%: «:U» -> «y%: U => T»"),
];

/// The expressions of a type.
pub const FORMS: &[(&str, &str)] = &[
    ("T", "ident(«T»)"),
    ("T", "«|T» |> ident()«~~\n|> tap fn y% -> io.inspect(y%)~\n|> tap fn y% ->\n_ = y%\nend~\n|> tap fn _ -> end»"),
    ("T", "pick(«Bool», «T», «T»)"),
    ("T", "begin\nb% = «T»\n«b%: T => T»\nend"),
    ("T", "begin\nb% = «U»\n«b%: U => T»\nend"),
    ("T", "if «Bool» then\n«T»\nelse\n«T»\nend"),
    ("T", "case Some(«T»)\nSome(y%) -> «y%: T => T»\nNone -> «T»\nend"),
    ("T", "case Opt.Has(«T»)\n.Has(y%) -> «y%: T => T»\n.Nothing -> «T»\nend"),
    ("T", "apply(«U», «fn Fn<U, T>»)"),
    ("T", "«|U»\n|> then fn y% -> «y%: U => T»"),
    ("T", "(«T», «U»).first"),
    ("T", "(«U», «T»).second"),
    ("T", "begin\nf%: «:Fn<U, T>» = «Fn<U, T>»\nf%(«U»)\nend"),
    ("T", "begin\nf%: «:Box<Fn<U, T>>» = Box{v: fn y%: «:U» -> «y%: U => T»}\nf%.v(«U»)\nend"),
    ("T", "begin\nf% = («m», (fn y%: «:U» -> «y%: U => T», «m»))\nf%.second.first(«U»)\nend"),
    ("T", "begin\nf% = fn y%: «:T» -> pick(«Bool», y%, «T»)\nf%(«T»)\nend"),
    ("T", "Option.with_default(«Option<T>», «T»)"),
    ("T", "Result.with_default(«Result<T>», «T»)"),
    ("T", "Result.with_default(Err(\"no\"), «T»)"),
    ("T", "first_or([«T», «T»], «T»)"),
    ("T", "first_or([], «T»)"),
    ("T", "first_or(wrap(«T»), «T»)"),
    ("T", "(Box{v: «T»}).v"),
    ("T", "unbox(box(«T»))"),
    ("T", "Iter.reduce([«U»], «T», fn _, y% -> «y%: U => T»)"),
    ("T", "Iter.reduce([«T», «T»], «T», fn a%, y% -> pick(«Bool», a%, y%))"),
    ("T", "first_or(Iter.map([«U»], «fn Fn<U, T>») |> Iter.to_list(), «T»)"),
    ("T", "Option.map(Some(«U»), «fn Fn<U, T>»)\n|> Option.with_default(«T»)"),
    ("T", "begin\nfn l%«?T»(y%: «:U») -> «:T»\n«y%: U => T»\nend\nl%«?T»(«U»)\nend"),
    ("T", "begin\nfn a%() -> «:Result<T>»\nt% = try ok(«T»)\nOk(t%)\nend\ncase a%()\nOk(r) -> r\nErr(_) -> «T»\nend\nend"),
    ("Int", "«@Int» «~+~-~*» «@Int»"),
    ("Int", "«@Int» «~&&&~|||~^^^» «@Int»"),
    ("Int", "~~~«@Int» >>> 2 <<< 1"),
    ("Int", "case «Meters»\nMeters(k) -> k\nend"),
    ("Int", "Iter.count(«List<U>»)"),
    ("Int", "Iter.count(«~1..~2..=»«n+1»)"),
    ("String", "«@String» + «@String»"),
    ("String", "show(«D»)"),
    ("String", "Display.to_string(«D»)"),
    ("String", "\"[${«D»}]\""),
    ("String", "String.join(Iter.map([«D»], «fn Fn<D, String>»), \",\")"),
    ("Bool", "«@E» «~==~!=» «@E»"),
    ("Bool", "same?(«E», «E»)"),
    ("Bool", "not «@E» == «@E»"),
    ("Bool", "«@Bool» «~and~or» «@Bool»"),
    ("Bool", "Option.some?(«Option<U>»)"),
    ("Bool", "«~~not »Iter.any_match?([«U»], «fn Fn<U, Bool>»)"),
    ("Bool", "[«U»] |> not Iter.any_match?(«fn Fn<U, Bool>»)"),
    ("Bool", "«@Shape» is .Circle(_)"),
    ("Bool", "not «@Shape» is (.Square(_) or .Dot)"),
    ("Bool", "[«U»] is [_, ..]"),
    ("Bool", "«@E» in [«E», «E»]"),
    ("Bool", "not «@Int» in 1..10"),
    ("Meters", "Meters(«Int»)"),
    ("Meters", "«|Int» |> Meters()"),
    ("Shape", "Shape.Circle(«Int»)"),
    ("List<U>", "[«U», «U»]"),
    ("List<U>", "[«U», ..«@List<U>»]"),
    ("List<U>", "wrap(«U»)"),
    ("List<U>", "Iter.map([«W»], «fn Fn<W, U>») |> Iter.to_list()"),
    ("List<U>", "Iter.filter(«List<U>», «fn Fn<U, Bool>») |> Iter.to_list()"),
    ("List<Int>", "Iter.sort(«List<Int>», «~.Ascending~.Descending»)"),
    ("List<String>", "«|List<String>» |> Iter.sort_by(.Descending, fn k% -> k%)"),
    ("List<Int>", "«|List<Int>» |> Iter.sort_with(fn a%, b% -> if a% < b% then .Greater else .Less)"),
    ("Option<U>", "Some(«U»)"),
    ("Option<U>", "pick(«Bool», None, Some(«U»))"),
    ("Option<U>", "List.first(«List<U>»)"),
    ("Result<U>", "ok(«U»)"),
    ("Result<U>", "pick(«Bool», Err(\"bad\"), Ok(«U»))"),
    ("Tuple<U, W>", "(«U», «W»)"),
    ("Box<U>", "Box«~{v: «U»}~({v: «U»})»"),
    ("Box<U>", "box(«U»)"),
    ("Opt<U>", "Opt.Has(«U»)"),
    ("Opt<U>", "pick(«Bool», Opt.Nothing, Opt.Has(«U»))"),
    ("Fn<U, T>", "fn y%: «:U» -> «y%: U => T»"),
    ("Fn<U, T>", "fn y%: «:U» ->\nb% = «y%: U => T»\nb%\nend"),
    ("Fn<T, T>", "fn y%: «:T» -> ident(y%)"),
    ("Fn<Int, Meters>", "Meters"),
    ("Fn<Int, Shape>", "Shape.Circle"),
];

/// What is done with a value of the first type to have one of the second.
pub const USES: &[(&str, &str, &str)] = &[
    ("U", "T", "begin\n_ = «x»\n«T»\nend"),
    ("T", "T", "«x»"),
    ("T", "T", "ident(«x»)"),
    ("T", "T", "«x» |> ident()"),
    ("D", "String", "show(«x»)"),
    ("D", "String", "\"<${«x»}>\""),
    ("D", "String", "Display.to_string(«x»)"),
    ("E", "Bool", "«x» == «x»"),
    ("E", "Bool", "same?(«x», «E»)"),
    ("List<U>", "Int", "«~Iter.count(«x»)~«x» |> Iter.count()~tally(«x»)»"),
    ("Meters", "Int", "case «x»\nMeters(k) -> k\nend"),
    ("Meters", "Int", "begin\nMeters(k) = «x»\nk\nend"),
    ("Shape", "Int", "case «x»\n.Circle(r) or .Square(r) when r > 2 -> r\n.Circle(_) or .Square(_) or .Dot -> 0\nend"),
    ("Shape", "Int", "case «x»\n.Circle(r) -> r\n.Square(s) -> s * s\n.Dot -> 0\nend"),
    ("Option<U>", "Bool", "Option.some?(«x»)"),
    ("Result<U>", "Bool", "Result.ok?(«x»)"),
    ("Tuple<T, U>", "T", "«x».first"),
    ("Tuple<T, U>", "T", "begin\n(a, _)«~~ as whole» = «x»\n«~~_ = 1\n»a\nend"),
    ("Tuple<U, T>", "T", "«x».second"),
    ("Box<T>", "T", "«x».v"),
    ("Box<T>", "T", "begin\n{v:} = «x»\nv\nend"),
    ("Box<T>", "T", "unbox(«x»)"),
    ("Option<T>", "T", "case «x»\n«~Some(y) -> y~Some(y) as whole -> Option.with_default(whole, y)»\nNone -> «T»\nend"),
    ("Option<T>", "T", "Option.with_default(«x», «T»)"),
    ("Result<T>", "T", "case «x»\n«~Ok(y) -> y~Ok(y) as whole -> Result.with_default(whole, y)»\nErr(_) -> «T»\nend"),
    ("Result<T>", "T", "Result.with_default(«x», «T»)"),
    ("Opt<T>", "T", "case «x»\n.Has(y) -> y\n.Nothing -> «T»\nend"),
    ("List<T>", "T", "first_or(«x», «T»)"),
    ("List<T>", "T", "Iter.reduce(«x», «T», fn a, y -> pick(«Bool», a, y))"),
    ("List<T>", "T", "case «x»\n[] -> «T»\n[y, ..] -> y\nend"),
    ("Fn<U, T>", "T", "«x»(«U»)"),
    ("Fn<U, T>", "T", "apply(«U», «x»)"),
    ("Fn<U, T>", "T", "«|U» |> «x»()"),
    ("Tuple<Fn<U, T>, W>", "T", "«x».first(«U»)"),
    ("Tuple<W, Fn<U, T>>", "T", "«x».second(«U»)"),
    ("Box<Fn<U, T>>", "T", "«x».v(«U»)"),
];

/// Statements for a block of their own. What is above `----` goes above the
/// program.
pub const BLOCKS: &[&str] = &[
    // Types of the block.
    "struct Local%\nv: «:U»\nend\nio.inspect(Local%{v: «U»})\n",
    "enum Local%\nHas «:U»\nEmpty\nend\nio.inspect(Local%.Has(«U»))\n",
    "type Local% «:U» end\nio.inspect(Local%(«U»))\n",
    // Functions that call themselves and each other.
    "io.inspect(«~len_of~evens~odds~drop_all»(«List<U>»))\n",
    "io.inspect(count_from(«List<U>», «n»))\n",
    "io.inspect(last_or(«List<U>», «U»))\n",
    "io.inspect(stack(Box{v: «U»}, «n»))\n",
    // A distinct type over a value that the machine holds its own way.
    "type Wrap% Decimal end\nw% = Wrap%(«n».5d)\nWrap%(d%) = w%\nio.inspect((d%, w%))\nio.inspect([«n».25d, 1.0d] |> Iter.map(Wrap%) |> Iter.map(fn Wrap%(d) -> d) |> Iter.to_list())\n",
    "type Wrap% Bytes end\nw% = String.to_bytes(\"b«n»\") |> Wrap%()\nio.inspect(case w%\nWrap%(b) -> b\nend)\n",
    "type Wrap% Codepoint end\nw% = Wrap%('«~a~b~z»')\nio.inspect([w%, w%])\n",
    "type Wrap% Unit end\nWrap%(u%) = Wrap%(Unit)\nio.inspect(u%)\n",
    "type Wrap% «~Option<Decimal> end\nw% = Wrap%(Some(«n».5d))~List<Decimal> end\nw% = Wrap%([«n».5d])~Map<String, Decimal> end\nw% = Wrap%({\"k\" => «n».5d})~Set<Decimal> end\nw% = Wrap%(Set[«n».5d])~Vector<Bytes> end\nw% = Wrap%(Vector[String.to_bytes(\"v\")])~(Decimal, Bytes) end\nw% = Wrap%((«n».5d, String.to_bytes(\"t\")))~Duration end\nw% = Wrap%(Duration.seconds(«n»))»\nWrap%(d%) = w%\nio.inspect((d%, w%))\n",
    "type Wrap% (Decimal) -> Decimal end\nWrap%(f%) = Wrap%(fn d: Decimal -> d + «n».5d)\nio.inspect(f%(1.0d))\n",
    // Arms that leave a loop.
    "l% = Iter.loop(0, fn i ->\ncase i\n«n» -> «~break i + «Int»~\nio.inspect(i)\nbreak i»\n-1 -> continue\n_ -> «~return i + 1~\nio.inspect(i)\nreturn i + 1»\nend\nend)\nio.inspect(l%)\n",
    "l% = Iter.loop(0, fn i ->\nif i == «n» then\nbreak i\nelse\nreturn i + 1\nend\nend)\nio.inspect(l%)\n",
    "l% = fn i%: Int -> Iter.loop(i%, fn i ->\ny = case i > «n»\nTrue -> break i\nFalse -> return i + 1\nend\ny\nend)\nio.inspect(l%(0))\n",
    "l% = Iter.map([1, 2, 3], fn y -> case y\n«n» -> «~break y + «Int»~break~continue»\n_ -> return y\nend) |> Iter.to_list()\nio.inspect(l%)\n",
    "l% = Iter.map([1, 2, 3], fn y -> if y < 2 then\ncontinue\nelse\nbreak y + «Int»\nend) |> Iter.to_list()\nio.inspect(l%)\n",
    "l% = [1, 2, 3] |> Iter.«~filter~drop_while»(fn y -> case y\n2 -> break\n_ -> return y == 1\nend) |> Iter.to_list()\nio.inspect(l%)\n",
    "l% = Iter.«~find~any_match?~all_match?»([1, 2, 3], fn y -> case y\n2 -> break«~~ True~ False»\n-1 -> continue\n_ -> return y == 1\nend)\nio.inspect(l%)\n",
    "Iter.each([1, 2, 3], fn y -> case y\n2 -> break\n_ -> continue\nend)\n",
    "l% = Iter.reduce([1, 2, 3], «Int», fn a, y -> case y\n«n» -> break a + y\n_ -> return a + y\nend)\nio.inspect(l%)\n",
    "l% = Iter.flat_map([1, 2, 3], fn y -> case y\n2 -> break [y, «Int»]\n_ -> return [y, y]\nend) |> Iter.to_list()\nio.inspect(l%)\n",
    "l% = Map.map_values({\"a\" => 1, \"b\" => 2}, fn y -> case y\n2 -> break y + «Int»\n_ -> return y * 10\nend)\nio.inspect(l%)\n",
    "_ = Iter.map([1, 2, 3, 4], fn y ->\n_ = y != «n» or begin\ncontinue\nend\n_ = y < «n+2» or begin\nbreak\nend\ny * 10\nend) |> Iter.to_list()\n",
    "fn step%(a: Int, y: Int) -> Int\ncase y\n2 -> «~break~break a + 7»\n_ -> return a + y * 10\nend\nend\n----\nio.inspect(Iter.reduce([1, 2, 3], step%, from: «Int»))\n",
    // A value whose type is an interface.
    "e%: Display = «~[«Int», «Int»] |> Iter.count()~«D»»\nio.print(Display.to_string(e%))\n",
    "(a%, b%): (Display, Int) = («D», «Int»)\nio.print(\"${Display.to_string(a%)} ${b%}\")\n",
    "e%: (Display, Int) = («D», «Int»)\n(a%, b%) = e%\nio.print(\"${Display.to_string(a%)} ${Int.to_string(b%)}\")\n",
    "e%: Map<String, Display> = Map.put(Map.put({}, \"a\", «D»), \"b\", «Bool»)\nio.print(Map.values(e%) |> Iter.map(Display.to_string) |> String.join(\",\"))\n",
    "d%: Display = «D»\ne% = [{n: 1, d: d%}]\nio.print(e% |> Iter.with_index() |> Iter.map(fn (i, y) -> \"${Int.to_string(i)}:${Display.to_string(y.d)}\") |> String.join(\",\"))\n",
    "fn r%(c: Bool) -> Display\nif c then\nreturn «Int»\nend\n«String»\nend\nio.print(Display.to_string(r%(«Bool»)))\n",
    "fn r%(c: Bool) -> Display\nif c then «Box<Int>» else «Box<Int>»\nend\nio.print(Display.to_string(r%(«Bool»)))\n",
    "e%: Display = case «n»\n0 -> \"a\"\n_ -> \"b\"\nend\nio.print(Display.to_string(e%))\n",
    "fn f%(d: Display, n: Int) -> String\n\"${Display.to_string(d)}/${Int.to_string(n)}\"\nend\np% = fn n: Int -> f%(«D», n)\nio.print(p%(2) + f%(«D», 1))\n",
    "struct Held%\nd: Display\nend\ne% = Held%{d: «D»}\nio.print(Display.to_string(e%.d))\n",
    "e%: List<Display> = [«Int», «String»]\nio.print(e% |> Iter.map(Display.to_string) |> String.join(\",\"))\n",
    "e%: (Bool) -> Display = fn c -> if c then «n» else «n+1»\nio.print(Display.to_string(e%(«Bool»)))\n",
    // An empty list where the elements' type comes later.
    "f% = fn y: Int ->\nif y > 1 then\nreturn []\nend\nif y < 1 then\nreturn [y]\nend\n[y, y]\nend\nio.inspect(f%(«n»))\n",
    "fn f%(y: Int) -> List<Int>\nif y > 0 then\nio.inspect(f%(y - 1))\nend\n[]\nend\nio.inspect(f%(«n»))\n",
    "m% = [1, 2, 3]\n|> Iter.map(fn y ->\nif y > «n» then\nbreak []\nend\nif y > 1 then\nbreak [y]\nend\n[y, y]\nend)\n|> Iter.to_list()\nio.inspect(m%)\n",
    "o% = Iter.loop([1], fn a: List<Int> ->\nif Iter.count(a) > «n» then\nbreak []\nend\nif Iter.count(a) == 0 then\n«~break []~return []~break a»\nend\n[1, ..a]\nend)\nio.inspect(o%)\n",
    "io.print((«n», []) == («n», «~[]~[«n»]»))\n",
    "k%: Captured<List<Int>> = Captured{value: [], output: \"\", errors: \"\", transcript: \"\"}\nio.inspect(k%.value)\n",
    // An enum with a struct in it, behind an `Iter`.
    "struct Ring%\nr: Int\nend\nenum Fig%\nembeds Ring%\nPt%\nend\nc% = Ring%{r: «n»}\ni%: Iter<Fig%> = [c%, Fig%.Pt%]\nio.print(Iter.count(i%))\ntype Pair% (Iter<Fig%>, Int) end\nPair%(j%, q%) = Pair%([c%], «n»)\nio.print(Iter.count(j%) + q%)\n",
    "struct Ring%\nr: Int\nend\nenum Fig%\nembeds Ring%\nPt%\nend\nstruct Held%\nit: Iter<Fig%> = [Ring%{r: 1}]\nn: Int = 0\nend\nh% = Held%{}\ng% = {..h%, it: [Ring%{r: «n»}, Fig%.Pt%]}\nio.print(Iter.count(g%.it))\n",
    "v%: Vector<Iter<Int>> = Vector[[«n»], [1, 2]]\nio.print(v% |> Iter.map(Iter.count) |> Iter.reduce(0, fn t, c -> t + c))\n",
    // Iterators of functions, and of types that have their own.
    "f% = [fn y: Int -> y + «n», fn y: Int -> y * 2]\nio.inspect(«~Iter.concat(f%, f%)~Iter.flatten([f%, f%])~[fn y: Int -> y, ..f%]~Iter.to_vector(f%)» |> Iter.map(fn f -> f(«n»)) |> Iter.to_list())\n",
    "f% = [fn y: Int -> y + «n», fn y: Int -> y * 2]\nio.inspect(Iter.zip([1, 2], f%) |> Iter.map(fn (n, f) -> f(n)) |> Iter.to_list())\nio.inspect(Iter.chunks(f%, «~1~2») |> Iter.map(fn c -> Iter.count(c)) |> Iter.to_list())\nio.inspect(Map.keys(Iter.group_by(f%, fn f -> Int.remainder(f(«n»), 2))))\n",
    "io.inspect(«~Iter.repeat(fn y: Int -> y + «n»)~Iter.iterate(fn y: Int -> y, fn f -> fn y: Int -> f(y) + 1)» |> Iter.take(«n+1») |> Iter.map(fn f -> f(1)) |> Iter.to_list())\n",
    "v% = Vector[fn y: Int -> y + «n»]\ncase Vector.get(v%, «~0~1»)\nSome(f) -> io.inspect(f(1))\nNone -> io.inspect(0)\nend\nm% = {\"a\" => fn y: Int -> y + «n»}\ncase Map.get(m%, \"a\")\nSome(f) -> io.inspect(f(1))\nNone -> io.inspect(0)\nend\n",
    "io.inspect([\"ab\", \"c\"] |> Iter.flat_map(«~fn s -> s~fn s -> 1..String.length(s) + «n»~fn s -> Set[s]~fn s -> Vector[s, s]») |> Iter.to_list())\n",
    "io.inspect(Iter.flatten(«~[\"ab\", \"c\"]~[1..«n+1», 2..=«n+3»]~[Set[1], Set[«n»]]~Vector[Vector[1], Vector[2, «n»]]») |> Iter.to_list())\n",
    "struct ItPair%\na: Int\nb: Int\nend\n\nimpl Iter for ItPair%\nfn each_while?(p: ItPair%, yield: (Int) -> Bool) -> Bool\nif yield(p.a) then yield(p.b) else False\nend\n\nfn known_count(_p: ItPair%) -> Option<Int>\nSome(2)\nend\nend\n----\np% = ItPair%{a: «n», b: 2}\nfn total%(xs: Iter<Int>) -> Int\nIter.count(xs)\nend\nio.inspect(total%(p%))\nio.inspect(Iter.known_count(p%))\nio.inspect(p% |> Iter.map(fn y -> y + 1) |> Iter.to_list())\n",
    "type ItId% Int end\n\nderive Equatable for ItId%\nderive Comparable for ItId%\n\nimpl Discrete for ItId%\nfn next(ItId%(n)) -> Option<ItId%>\nif n >= 9 then None else Some(ItId%(n + 1))\nend\nend\n----\nr% = ItId%(1)..ItId%(«n+1»)\nio.inspect(r% |> Iter.map(fn ItId%(n) -> n) |> Iter.to_list())\nio.inspect(Iter.known_count(r%))\nio.inspect(ItId%(«n»)..=ItId%(«n+2») |> Iter.count())\n",
    "io.print(Range.to_string(«n»..«n+3»))\nio.inspect(Range.known_count(«n»..«n+3»))\nio.inspect(Range.each_while?(«n»..=«n+3», fn n -> n < 4))\nio.inspect(Iter.to_set([1..«n+1», 1..«n+1»]))\nio.inspect(Range.contains?(False..=True, «Bool»))\n",
    "g% = Iter.loop(fn y: Int -> y, fn g ->\nif g(0) > «n» then break g\nfn y: Int -> g(y) + 1\nend)\nio.inspect(g%(1))\n",
    "o%: Option<Int> = Some(«n+1»)\nio.inspect(Iter.loop(0, fn n ->\nif n > 6 then break n\nif Some(v) = o% then n + v else n + 1\nend))\n",
    "fn t%(xs: Iter<Int>) -> Int\nIter.count(xs)\nend\nio.inspect(t%(Set[]))\nio.inspect(t%(Vector[]) + t%(Set[1, «n+1»]))\n",
    // Patterns with patterns in them.
    "type Pr% (Int, String) end\nv% = (Pr%(«n», \"«~a~b»\"), «n+1»)\nio.inspect(case v%\n(Pr%(«n», \"a\"), _) -> 1\n(Pr%(n, _), 3) -> n\n_ -> 0\nend)\n(Pr%(p%, _), q%) = v%\nio.inspect(p% + q%)\n",
    "type Pr% (Int, String) end\nfn f%(m: Option<(Pr%, Int)>) -> Int\nSome((Pr%(y, _), «n»)) = m else return -1\ny\nend\nio.inspect(f%(Some((Pr%(4, \"a\"), «~0~1~2»))))\nio.inspect(f%(None))\n",
    "type Pr% (Int, String) end\nenum Pe%\nRec {p: Pr%}\nDist Pr%\nTp (Pr%, Int)\nNope\nend\ne% = Pe%.«~Rec{p: Pr%(«n», \"a\")}~Dist(Pr%(«n», \"a\"))~Tp((Pr%(«n», \"a\"), 1))~Nope»\nio.inspect(case e%\n.Rec{p: Pr%(n, \"a\")} -> n\n.Dist(Pr%(n, _) as _w) -> n + 10\n.Tp((Pr%(n, _), m)) -> n + m\n_ -> 0\nend)\n",
    "type Stk% List<Int> end\nr% = {r: 1, q: Stk%([«n», 2])}\nio.inspect(case r%\n{q: «~~Stk%»[h, ..], ..} -> h\n_ -> 0\nend)\n",
    "enum Pa%\nNum Int\nRec {w: Int, h: Int}\nDot\nend\ntypealias Al% Pa%\na%: Pa% = Al%.«~Num(«n»)~Rec{w: 2, h: «n»}~Dot»\nio.inspect(case a%\nAl%.Num(n) -> n\n.Rec({w: 1, h:}) -> h + 100\nAl%.Rec{w:, h:} -> w * h\nAl%.Dot -> -1\nend)\n",
    "enum Op%\nUn {f: (Int) -> Int, k: Int}\nBi {f: (Int) -> Int, k: Int, m: Int}\nend\no% = Op%.«~Un{f: fn y -> y + 1, k: «n»}~Bi{f: fn y -> y * 2, k: «n», m: 1}»\ng% = o%.f\nio.inspect(g%(o%.k))\n",
    "type Kv% Map<String, Int> end\nm% = {\"k\" => Kv%({\"«~a~b»\" => «n»})}\nio.inspect(case m%\n{\"k\" => «~~Kv%»{\"a\" => v}} -> v\n_ -> 0\nend)\n",
    "io.inspect(case \"/p/«n»\"\n\"/p/\" + rest -> rest\n_ -> \"\"\nend)\n",
    "test\nassert \"/p/\" + s% = \"/p/«n»\"\nio.inspect(s%)\n",
    "io.inspect(case [«n», 2]\n[_, _, _] -> 0\n[..rest] -> Iter.count(rest)\nend)\n",
    // Calls with defaults, labels and functions as values.
    "fn f%(a: Int, b: Int = a + «n», c: Int = 0) -> Int\na * 100 + b * 10 + c\nend\ng% = «~f%~fn y: Int -> f%(y, c: 1)~fn y: Int -> f%(c: 2, a: y)»\nio.inspect(«~g%~f%»(1))\n",
    "f% = fn y: Int, z: Int = y + «n» -> y * z\ng% = fn -> «~f%(2)~f%(z: 3, y: 2)~(fn a: Int -> f%(a, 3))(2)»\nio.inspect(g%())\n",
    "p% = fn y: Option<Result<Int, String>> -> pick(«Bool», y, Some(Ok(«n»)))\nio.inspect(p%(None))\n",
    "fn swap%<A, B>((a, b): (A, B), keep: Bool = False, fallback: A = a) -> (B, A)\nif keep then\n(b, fallback)\nelse\n(b, a)\nend\nend\n----\nio.inspect(swap%(keep: «Bool», («n», \"x\")))\nio.inspect(swap%((«n», «Bool»), fallback: 9, keep: «Bool»))\n",
    "type Adder% end\n\nimpl Literal for Adder%\nfn from_fragments(fragments: List<Fragment<Int>>) -> (Int) -> Int\nn = Iter.count(fragments)\nfn y -> y + n\nend\nend\n----\nl% = Adder%\"a${«n»}\"\nio.inspect(l%(1))\n",
    // Tasks and streams.
    "t% = concurrent s%\nk% = Task.spawn(body: fn -> «n», scope: s%)\nTask.await(task: k%)\nend\nio.inspect(t%)\n",
    "t% = concurrent s%\nr% = Stream.new(produce: fn e -> Emitter.emit(e, value: «n»), owner: s%)\nStream.next(stream: r%)\nend\nio.inspect(t%)\n",
    "t% = Task.with_timeout(body: fn -> «n», timeout: Duration.seconds(5))\nio.inspect(t%)\n",
    "t% = «~Vector[«n», 2]~1..=«n+1»~[«n»]» |> Task.map(fn y: Int -> y * 2, max_running: 2) |> Iter.to_list()\nio.inspect(t%)\n",
    // `and` and `or` whose right side leaves.
    "fn f%?(y: Int) -> Bool\nb = y > «n» «~and~or» begin\nreturn True\nend\nb\nend\nio.inspect(f%?(1))\nio.inspect(f%?(5))\n",
    "fn f%(y: Int, z: Bool) -> String\nb = y > «n» or z and «~(if y > 2 then return \"l\" else return \"m\")~not case y\n1 -> return \"l\"\n_ -> return \"m\"\nend»\n\"${b}\"\nend\nio.inspect(f%(«n+1», «Bool»))\nio.inspect(f%(0, «Bool»))\n",
    "fn h%(y: Int) -> Result<Int, String>\nif Int.remainder(y, 2) == 0 then Ok(y) else Err(\"odd ${y}\")\nend\nfn t%(y: Int) -> Result<Bool, String>\nOk(y > «n» «~and~or» try h%(y) > 0)\nend\nio.inspect(t%(1))\nio.inspect(t%(4))\n",
    // Values made of values: updates, hashes, equality.
    "struct U%\nname: String\nage: Int\nend\nu% = U%{name: \"n\", age: «n»}\nio.inspect({..u%, age: old + 1})\nio.inspect(Struct.update(updates: {age: «Int»}, original: u%))\n",
    "b% = begin\nstruct Lk%<T>\nn: T\nend\nLk%{n: «n»}\nend\nio.inspect(b%)\nio.inspect(b%.n + 1)\n",
    "io.inspect(Hashable.hash({a: «n», b: \"x\"}) == Hashable.hash({b: \"x\", a: «~1~2»}))\n",
    "r% = Some(Range.from(«n»))\nio.inspect(r%)\nio.inspect(r% == Some(Range.from(1)))\n",
    "m%: Map<String, Iter<Int>> = {\"a\" => [«n», 2] |> Iter.map(fn y: Int -> y + 1)}\nio.inspect(Map.get(m%, \"a\") |> Option.map(fn it: Iter<Int> -> Iter.to_list(it)))\n",
    "type Mk% end\n\nderive Equatable for Mk%\n\nenum Kd%\nPlain\nMarked Mk%\nPinged Unit\nTagged {m: Mk%, n: Int}\nend\n\nderive Equatable for Kd%\n----\nv% = Kd%.«~Marked(Mk%)~Pinged(Unit)~Tagged{m: Mk%, n: «n»}~Plain»\nio.inspect([(v%, 1)])\nio.inspect(v% == Kd%.Tagged{m: Mk%, n: 1})\nio.print(case v%\n.Pinged(u) -> Debug.inspect(u)\n.Marked(m) -> Debug.inspect(m)\n_ -> \"other\"\nend)\n",
    "enum Tr%\nLeaf\nNode (Tr%, Int)\nend\n\nimpl Equatable for Tr%\nfn equal?(a: Tr%, b: Tr%) -> Bool\ncase (a, b)\n(.Leaf, .Leaf) -> True\n(.Node((l, y)), .Node((r, z))) -> y == z and l == r\n_ -> False\nend\nend\nend\n----\nn% = Tr%.Node((Tr%.Node((Tr%.Leaf, «n»)), 1))\nio.inspect(n% == Tr%.Node((Tr%.Node((Tr%.Leaf, 1)), 1)))\nio.inspect(Tr%.Leaf != n%)\n",
    // `defer` with each way of leaving.
    "l% = fn y: Int ->\ndefer io.print(\"first «n»\")\ndefer io.print(\"second\")\nif y > «n» then\nreturn y * 2\nend\ny + 1\nend\nio.inspect(l%(1) + l%(3))\n",
    "l% = Iter.loop(«n», fn n ->\ndefer io.print(\"leave\")\nif n == 3 then\nreturn n + 2\nend\nif n > 3 then\ndefer io.print(\"guard\")\nbreak n * 10\nend\nn + 1\nend)\nio.inspect(l%)\n",
    "l% = [1, 2, 3, 4]\n|> Iter.filter(fn y ->\ndefer io.print(\"seen\")\nif y == «n» then\ncontinue\nend\nif y > «n+1» then\nbreak\nend\nTrue\nend)\n|> Iter.to_list()\nio.inspect(l%)\n",
    "r% = fn y: Int ->\ndefer io.print(\"tried\")\nchecked: Result<Int, String> = if y > «n» then Ok(y) else Err(\"low\")\nv = try checked\nOk(v + 1)\nend\nw%: Result<Int, String> = r%(2)\nio.inspect(w%)\n",
    // Updates of a value that something else holds too, and of one that
    // nothing does.
    "l% = Iter.reduce(1..«n+3», Vector[], fn a, y -> Vector.push(a, y))\nk% = Vector.push(l%, 0)\nio.inspect((l%, k%))\n",
    "m% = Iter.reduce(1..«n+3», {}, fn a, y -> Map.put(a, y, y * 2))\nk% = Map.put(m%, 1, 0)\nio.inspect((m%, k%))\n",
    "struct Acc%\nxs: List<Int> = []\ncount: Int = 0\nend\na% = Acc%{}\nb% = Iter.reduce(1..«n+3», a%, fn a, y -> {..a, xs: [y, ..old], count: old + 1})\nio.inspect((a%, b%))\n",
];

pub const GENERIC_TYPES: &str = "struct Box<T>
v: T
end

enum Opt<T>
Has T
Nothing
end

derive Equatable for Box<T>

derive Display for Box<T>

derive Equatable for Opt<T>
";

pub const PLAIN_TYPES: &str = "type Meters Int end

enum Shape
Circle Int
Square Int
Dot
end
";

/// Functions that the templates call, each after those that call it.
pub const FUNCTIONS: &str = "fn ident<T>(x: T) -> T
x
end

fn pick<T>(c: Bool, a: T, b: T) -> T
if c then a else b
end

fn wrap<T>(x: T) -> List<T>
[x]
end

fn first_or<T>(xs: List<T>, d: T) -> T
Option.with_default(List.first(xs), d)
end

fn apply<T, U>(x: T, f: (T) -> U) -> U
f(x)
end

fn show<T>(x: T) -> String where T: Display
Display.to_string(x)
end

fn tally<T>(xs: Iter<T>) -> Int
Iter.count(xs)
end

fn same?<T>(a: T, b: T) -> Bool where T: Equatable
a == b
end

fn box<T>(x: T) -> Box<T>
Box{v: x}
end

fn unbox<T>(b: Box<T>) -> T
b.v
end

fn ok<T>(x: T) -> Result<T, String>
Ok(x)
end

fn len_of<T>(xs: List<T>) -> Int
case xs
[] -> 0
[_, ..rest] -> 1 + len_of(rest)
end
end

fn count_from<T>(xs: List<T>, acc: Int) -> Int
case xs
[] -> acc
[_, ..rest] -> count_from(rest, acc + 1)
end
end

fn evens<T>(xs: List<T>) -> List<T>
case xs
[] -> []
[x, ..rest] -> [x, ..odds(rest)]
end
end

fn odds<T>(xs: List<T>) -> List<T>
case xs
[] -> []
[_, ..rest] -> evens(rest)
end
end

fn last_or<T>(xs: List<T>, d: T) -> T
case xs
[] -> d
[x, ..rest] -> last_or(rest, x)
end
end

fn drop_all<T>(xs: List<T>) -> Int
case xs
[] -> 0
[_, ..rest] -> Iter.map([rest], fn r -> 1 + drop_all(r)) |> Iter.reduce(0, fn a, b -> a + b)
end
end

fn stack<T>(b: Box<T>, n: Int) -> List<Box<T>>
1..=n |> Iter.reduce([b], fn acc, _ -> [b, ..acc])
end
";

/// The imports, by a word that needs each.
pub const IMPORTS: &[(&str, &str)] = &[
    ("Duration", "std::duration.Duration"),
    ("Captured", "std::io.Captured"),
    ("Fragment", "std::literals.{Fragment, Literal}"),
    ("Stream", "std::streams.{Emitter, Stream}"),
    ("Task", "std::tasks.Task"),
    ("io", "std::io"),
    ("peek", "std::io.{inspect as peek}"),
];
