package vmrunner_test

import (
	"bytes"
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
	"github.com/nomi-language/nomi/vmrunner"
)

// webImage lowers src as `nomi build --web` does and answers its image.
func webImage(t *testing.T, src string) []byte {
	t.Helper()
	path := filepath.Join(t.TempDir(), "main.nomi")
	if err := os.WriteFile(path, []byte(src), 0o644); err != nil {
		t.Fatal(err)
	}
	p, err := vmhost.Load(path)
	if err != nil {
		t.Fatal(err)
	}
	img, _, err := p.BuildExportsImage()
	if err != nil {
		t.Fatal(err)
	}
	return img
}

const hangman = `import std::io
import std::json.{ToJson, FromJson}

struct Game
    word: String
    guesses: List<String>
end

derive ToJson for Game
derive FromJson for Game

enum Outcome
    Won
    Lost
    Playing {left: Int}
end

derive ToJson for Outcome
derive FromJson for Outcome

once alphabet = load_alphabet()

fn load_alphabet() -> String
    io.print("loading the alphabet")
    "abcdefghijklmnopqrstuvwxyz"
end

export fn new_game(word: String) -> Game
    Game{word:, guesses: []}
end

export fn guess(game: Game, letter: String) -> Game
    {..game, guesses: [letter, ..game.guesses]}
end

export fn outcome(game: Game) -> Outcome
    left = 6 - Iter.count(game.guesses)
    if left <= 0 then Outcome.Lost else Outcome.Playing{left:}
end

export fn describe(o: Outcome) -> String
    case o
        Outcome.Won -> "won"
        Outcome.Lost -> "lost"
        Outcome.Playing{left:} -> "${left} left"
    end
end

export fn divide(a: Int, b: Int) -> Int
    a / must NonZeroInt.option_from(b)
end

export fn huge() -> Int
    9007199254740993
end

export fn shout(text: String)
    io.print(String.uppercase(text))
end

export fn letters() -> Int
    String.length(alphabet)
end

export fn mean(xs: List<Float>) -> Float
    Iter.reduce(xs, 0.0, fn sum, x -> sum + x) / Int.to_float(Iter.count(xs))
end

export fn unique(xs: Vector<String>) -> Set<String>
    Iter.to_set(xs)
end
`

func start(t *testing.T, src string) (*vmrunner.Instance, *bytes.Buffer) {
	t.Helper()
	var out, errOut bytes.Buffer
	in, err := vmrunner.Start(webImage(t, src), &out, &errOut, nil)
	if err != nil {
		t.Fatalf("Start: %v", err)
	}
	t.Cleanup(func() { in.Close() })
	return in, &out
}

func call(t *testing.T, in *vmrunner.Instance, name, args string) string {
	t.Helper()
	got, err := in.Call(context.Background(), name, []byte(args))
	if err != nil {
		t.Fatalf("%s(%s): %v", name, args, err)
	}
	return string(got)
}

func callFails(t *testing.T, in *vmrunner.Instance, name, args, want string) {
	t.Helper()
	got, err := in.Call(context.Background(), name, []byte(args))
	if err == nil {
		t.Fatalf("%s(%s) answered %s, want the error %q", name, args, got, want)
	}
	if !strings.Contains(err.Error(), want) {
		t.Fatalf("%s(%s): error %q, want it to contain %q", name, args, err, want)
	}
}

func TestInstance_CallsRoundTripStructsAndEnums(t *testing.T) {
	in, _ := start(t, hangman)
	game := call(t, in, "new_game", `["pipeline"]`)
	if game != `{"word":"pipeline","guesses":[]}` {
		t.Fatalf("new_game answered %s", game)
	}
	game = call(t, in, "guess", `[`+game+`, "e"]`)
	if game != `{"word":"pipeline","guesses":["e"]}` {
		t.Fatalf("guess answered %s", game)
	}
	o := call(t, in, "outcome", `[`+game+`]`)
	if o != `{"Playing":{"left":5}}` {
		t.Fatalf("outcome answered %s", o)
	}
	if got := call(t, in, "describe", `[`+o+`]`); got != `"5 left"` {
		t.Fatalf("describe answered %s", got)
	}
	if got := call(t, in, "describe", `["Lost"]`); got != `"lost"` {
		t.Fatalf("describe answered %s", got)
	}
	// A whole JSON number is a Float argument too, as JavaScript sends 2.0.
	if got := call(t, in, "mean", `[[1, 2.5, 3]]`); got != "2.1666666666666665" {
		t.Fatalf("mean answered %s", got)
	}
	// A Vector and a Set cross as arrays.
	if got := call(t, in, "unique", `[["a", "a"]]`); got != `["a"]` {
		t.Fatalf("unique answered %s", got)
	}
}

const results = `import std::json.{FromJson, ToJson}

struct Lookup
    id: Int
    answer: Result<String, String>
end

derive ToJson for Lookup
derive FromJson for Lookup

export fn halve(n: Int) -> Result<Int, String>
    if Int.remainder(n, 2) == 0 then Ok(n / 2) else Err("${n} is odd")
end

export fn describe(r: Result<Int, String>) -> String
    case r
        Ok(n)  -> "ok ${n}"
        Err(e) -> "err ${e}"
    end
end

export fn settle(l: Lookup) -> Lookup
    {..l, answer: Result.map(l.answer, String.uppercase)}
end
`

// A Result crosses an exported function as an object with one key, as a
// derived enum's payload variant does: a result's two arms, an argument
// read back, and a struct field derived over it. An `Err` result is a
// value the host receives, not the call's failure. FromJson refuses an
// object with no key, both keys or another key, and anything not an
// object.
func TestInstance_AResultCrossesAsAnObjectWithOneKey(t *testing.T) {
	in, _ := start(t, results)
	even := call(t, in, "halve", `[8]`)
	if even != `{"Ok":4}` {
		t.Fatalf("halve(8) answered %s", even)
	}
	odd := string(in.CallResult(context.Background(), "halve", []byte(`[7]`)))
	if odd != `{"ok":{"Err":"7 is odd"}}` {
		t.Fatalf("halve(7) answered %s", odd)
	}
	if got := call(t, in, "describe", `[`+even+`]`); got != `"ok 4"` {
		t.Fatalf("describe(%s) answered %s", even, got)
	}
	if got := call(t, in, "describe", `[{"Err": "no"}]`); got != `"err no"` {
		t.Fatalf("describe of an Err answered %s", got)
	}
	if got := call(t, in, "settle", `[{"id": 7, "answer": {"Ok": "ada"}}]`); got != `{"id":7,"answer":{"Ok":"ADA"}}` {
		t.Fatalf("settle answered %s", got)
	}
	const arg = "argument `r` of `describe(r: Result<Int, String>) -> String`: "
	const shape = `expected Result as {"Ok": value} or {"Err": error}, got `
	callFails(t, in, "describe", `[{}]`, arg+shape+"object with no keys")
	callFails(t, in, "describe", `[{"Ok": 1, "Err": "x"}]`, arg+shape+`object with keys "Err", "Ok"`)
	callFails(t, in, "describe", `[{"ok": 1}]`, arg+shape+`object with keys "ok"`)
	callFails(t, in, "describe", `[3]`, arg+shape+"int")
	callFails(t, in, "describe", `[{"Ok": "4"}]`, arg+"Ok: expected Int, got string")
	callFails(t, in, "settle", `[{"id": 7, "answer": {"Err": 3}}]`,
		"argument `l` of `settle(l: Lookup) -> Lookup`: answer.Err: expected String, got int")
}

func TestInstance_EachFailureIsAnErrorAndTheNextCallRuns(t *testing.T) {
	in, _ := start(t, hangman)
	callFails(t, in, "divide", `[1, 0]`, "line 50: `NonZeroInt.option_from(b)` found nothing")
	if got := call(t, in, "divide", `[7, 2]`); got != "3" {
		t.Fatalf("divide after a trap answered %s", got)
	}
	callFails(t, in, "nope", `[]`, "no exported function `nope`; the exported functions are describe, divide, guess, huge, letters, mean, new_game, outcome, shout, unique")
	callFails(t, in, "divide", `[1]`, "`divide(a: Int, b: Int) -> Int` takes 2 arguments, and was called with 1")
	callFails(t, in, "divide", `{"a": 1}`, "the arguments to `divide(a: Int, b: Int) -> Int` must be a JSON array")
	callFails(t, in, "divide", `[1, "2"]`, "argument `b` of `divide(a: Int, b: Int) -> Int`: expected Int, got string")
	callFails(t, in, "guess", `[{"word": "x"}, "e"]`, "argument `game` of `guess(game: Game, letter: String) -> Game`: guesses: expected List<String>, got missing")
	callFails(t, in, "describe", `["Drawn"]`, `argument `+"`o`"+` of `+"`describe(o: Outcome) -> String`"+`: expected Outcome, got "Drawn"`)
	// An Int crosses as its exact digits at any size, in both directions:
	// nomi.js and nomi-wasi.js read one past 2^53 as a BigInt from the
	// number's own text, and write a BigInt argument as its digits.
	if got := call(t, in, "huge", `[]`); got != "9007199254740993" {
		t.Fatalf("huge answered %s", got)
	}
	if got := call(t, in, "divide", `[18014398509481986, 2]`); got != "9007199254740993" {
		t.Fatalf("divide of an Int past 2^53 answered %s", got)
	}
	if got := call(t, in, "new_game", `["ok"]`); got != `{"word":"ok","guesses":[]}` {
		t.Fatalf("new_game after the failures answered %s", got)
	}
}

func TestInstance_PrintsAndSharesOnceValuesAcrossCalls(t *testing.T) {
	in, out := start(t, hangman)
	if got := call(t, in, "shout", `["hi"]`); got != "null" {
		t.Fatalf("a Unit result answered %s", got)
	}
	for range 2 {
		if got := call(t, in, "letters", `[]`); got != "26" {
			t.Fatalf("letters answered %s", got)
		}
	}
	if out.String() != "HI\nloading the alphabet\n" {
		t.Fatalf("output %q, want the print and one forcing of the once value", out.String())
	}
}

func TestInstance_RunsMainFirst(t *testing.T) {
	src := "import std::io\n\nonce count = counted()\n\nfn counted() -> Int\n    io.print(\"counted\")\n    3\nend\n\n" +
		"fn main()\n    io.print(\"main ${count}\")\nend\n\nexport fn twice() -> Int\n    count * 2\nend\n"
	in, out := start(t, src)
	if got := call(t, in, "twice", `[]`); got != "6" {
		t.Fatalf("twice answered %s", got)
	}
	if out.String() != "counted\nmain 3\n" {
		t.Fatalf("output %q", out.String())
	}
	if ex := in.Exports(); len(ex) != 1 || ex[0].Signature != "twice() -> Int" {
		t.Fatalf("exports %+v", ex)
	}
}

func TestInstance_AFailingMainIsTheStartError(t *testing.T) {
	src := "fn main() -> Result<Unit, String>\n    Err(\"no setup\")\nend\n\nexport fn one() -> Int\n    1\nend\n"
	var out, errOut bytes.Buffer
	_, err := vmrunner.Start(webImage(t, src), &out, &errOut, nil)
	if err == nil || err.Error() != "error: no setup" {
		t.Fatalf("Start answered %v, want main's failure", err)
	}
}

// A boot that returns `Err` is the error Start and Boot answer, in place of
// an Instance, with the text `nomi run` prints, and the cleanup it
// registered has run.
func TestInstance_AFailingBootIsTheStartError(t *testing.T) {
	src := "import std::io\n\nstruct App\n    n: Int\nend\n\nfn boot(_startup: Startup) -> Result<App, String>\n    defer io.print(\"cleanup\")\n    Err(\"no database\")\nend\n\n" +
		"fn main()\n    io.print(\"main ran\")\nend\n\nexport fn one() -> Int\n    App.n\nend\n"
	for name, open := range map[string]func([]byte, *bytes.Buffer, *bytes.Buffer) (*vmrunner.Instance, error){
		"Start": func(image []byte, out, errOut *bytes.Buffer) (*vmrunner.Instance, error) {
			return vmrunner.Start(image, out, errOut, nil)
		},
		"Boot": func(image []byte, out, errOut *bytes.Buffer) (*vmrunner.Instance, error) {
			return vmrunner.Boot(image, out, errOut, nil, nil)
		},
	} {
		var out, errOut bytes.Buffer
		in, err := open(webImage(t, src), &out, &errOut)
		if in != nil || err == nil || err.Error() != "error: no database" {
			t.Fatalf("%s answered %v, %v; want no instance and the boot's failure", name, in, err)
		}
		if out.String() != "cleanup\n" {
			t.Fatalf("%s: output %q; want boot's cleanup and no main", name, out.String())
		}
	}
}

func TestInstance_ExportsListsSignatures(t *testing.T) {
	in, _ := start(t, hangman)
	var got []string
	for _, e := range in.Exports() {
		got = append(got, e.Signature)
	}
	want := "new_game(word: String) -> Game; guess(game: Game, letter: String) -> Game; outcome(game: Game) -> Outcome; " +
		"describe(o: Outcome) -> String; divide(a: Int, b: Int) -> Int; huge() -> Int; shout(text: String); letters() -> Int; mean(xs: List<Float>) -> Float; unique(xs: Vector<String>) -> Set<String>"
	if strings.Join(got, "; ") != want {
		t.Fatalf("exports\n%s\nwant\n%s", strings.Join(got, "; "), want)
	}
}

// Boot does not run main; Main runs it over the stdin Boot was given, as
// often as it is asked, on the booted program.
func TestInstance_BootLeavesMainToTheHost(t *testing.T) {
	src := "import std::io\n\nfn main()\n    case io.read_line()\n        Ok(Some(line)) -> io.print(\"main read ${line}\")\n        _ -> io.print(\"main read nothing\")\n    end\nend\n\n" +
		"export fn one() -> Int\n    1\nend\n"
	var out, errOut bytes.Buffer
	in, err := vmrunner.Boot(webImage(t, src), &out, &errOut, strings.NewReader("a line\n"), nil)
	if err != nil {
		t.Fatalf("Boot: %v", err)
	}
	defer in.Close()
	if out.Len() != 0 {
		t.Fatalf("Boot ran main: %q", out.String())
	}
	if got := call(t, in, "one", `[]`); got != "1" {
		t.Fatalf("one answered %s", got)
	}
	for range 2 {
		if err := in.Main(context.Background()); err != nil {
			t.Fatalf("Main: %v", err)
		}
	}
	if out.String() != "main read a line\nmain read nothing\n" {
		t.Fatalf("output %q", out.String())
	}
}

func TestInstance_MainOfAProgramWithNoMain(t *testing.T) {
	var out, errOut bytes.Buffer
	in, err := vmrunner.Boot(webImage(t, hangman), &out, &errOut, nil, nil)
	if err != nil {
		t.Fatalf("Boot: %v", err)
	}
	defer in.Close()
	if err := in.Main(context.Background()); err != vmrunner.ErrNoMain {
		t.Fatalf("Main answered %v, want ErrNoMain", err)
	}
}

// CallResult wraps each answer as the wasip1 reactor's nomi_call returns
// it.
func TestInstance_CallResultIsOkOrError(t *testing.T) {
	in, _ := start(t, hangman)
	if got := string(in.CallResult(context.Background(), "new_game", []byte(`["x"]`))); got != `{"ok":{"word":"x","guesses":[]}}` {
		t.Fatalf("new_game answered %s", got)
	}
	if got := string(in.CallResult(context.Background(), "shout", []byte(`["x"]`))); got != `{"ok":null}` {
		t.Fatalf("shout answered %s", got)
	}
	got := in.CallResult(context.Background(), "divide", []byte(`[1, 0]`))
	var answer struct {
		Ok    *json.RawMessage `json:"ok"`
		Error *string          `json:"error"`
	}
	if err := json.Unmarshal(got, &answer); err != nil || answer.Ok != nil || answer.Error == nil ||
		!strings.Contains(*answer.Error, "found nothing") {
		t.Fatalf("divide by zero answered %s (%v)", got, err)
	}
}
