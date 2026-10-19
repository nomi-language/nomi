package vmhost

// matrixLoweringGaps are the gaps the feature × context matrix found
// (feature_matrix_test.go): programs the front end accepts and the builder
// declines or panics on, each pinned by a minimal reproducer. They join
// knownLoweringGaps, so TestKnownLoweringGaps holds each reproducer to its
// decline. A gap whose reason the builder derives from the node alone
// (noSkip) excuses no matrix cell by that reason; mxKnown names the cells
// it fails by their shape.
var matrixLoweringGaps = []loweringGap{
	{
		name: "std container held as a program interface",
		fix: "builder and VM: a VM existential is the concrete value, and a dispatch selects the impl by the type name " +
			"the value carries (vm.runtimeTypeName); a List, Vector, Map, Set, Maybe or Result value carries none that " +
			"names its type arguments, so `s: Show = [1, 2]` needs the value boxed with its type at the erasure",
		reason: "a value of kind List<Int> held as the existential Show",
		src: `interface Show {
    fn show(value: self) -> String
}

impl Show for List<T> {
    fn show(xs: List<T>) -> String {
        "n${Iter.count(xs)}"
    }
}

fn main() {
    s: Show = [1, 2]
    _ = Show.show(s)
}
`,
	},
	{
		name: "a declined constructor argument leaves its block terminated",
		fix: "builder: `Some({...})` whose block argument holds an `Iter.loop` and a `case` with a `todo` arm, and " +
			"declines inside, is retried as a call of the constructor's function value, which appends to the block " +
			"the abandoned attempt terminated",
		reason: "ir: Block.Append after jump",
		panics: true,
		noSkip: true,
		src: `interface Show {
    fn show(value: self) -> String
}

enum Coin {
    Penny
    Dime
}

impl Show for Coin {
    fn show(c: Coin) -> String {
        case c {
            .Penny -> "p"
            .Dime -> "d"
        }
    }
}

fn main() {
    got = case Some(
        {
            m1 = Iter.loop(fn s1: Maybe<Show> = None -> {
                case s1 {
                    Some(_) -> break s1
                    None -> Some(Coin.Dime)
                }
            })

            case m1 {
                Some(p1) -> p1
                None -> todo
            }
        }
    ) {
        Some(p2) -> p2
        None -> todo
    }

    _ = Show.show(got)
}
`,
	},
}

// matrixCheckerGaps are the expressions the matrix found the checker
// leaving without a type. They join knownCheckerGaps.
var matrixCheckerGaps = []checkerGap{}

func init() {
	knownLoweringGaps = append(knownLoweringGaps, matrixLoweringGaps...)
	knownCheckerGaps = append(knownCheckerGaps, matrixCheckerGaps...)
}
