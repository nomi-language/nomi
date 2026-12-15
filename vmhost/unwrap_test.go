package vmhost_test

import (
	"bytes"
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// bangProgram is the declarations every `!` call case runs against: a
// sibling file, a local function, a function value, an interface's
// function, a generic function, and errors with and without Display.
const bangProgram = `import std::io
import helper

struct Oops
    code: Int
end

struct Nice
    why: String
end

impl Display for Nice
    fn to_string(n: Nice) -> String
        "nice: ${n.why}"
    end
end

struct User
    name: String
    nickname: Option<String>
end

enum Color
    Red
    Green
end

interface Scan
    fn scan(text: String) -> Option<self>
end

impl Scan for Int
    fn scan(text: String) -> Option<Int>
        String.to_int(text)
    end
end

fn half(n: Int) -> Result<Int, String>
    if Int.remainder(n, 2) == 0 then
        Ok(n / 2)
    else
        Err("${n} is odd")
    end
end

fn oops(n: Int) -> Result<Int, Oops>
    if n > 0 then Ok(n) else Err(Oops{code: n})
end

fn nice(n: Int) -> Result<Int, Nice>
    if n > 0 then Ok(n) else Err(Nice{why: "too small"})
end

fn first<T>(xs: List<T>) -> Option<T>
    List.first(xs)
end

fn pick(_u: User, _c: Color, _t: (Int, String), _cp: Codepoint, _d: Decimal, _f: Float, _b: Bool, _s: String) -> Option<Int>
    None
end

fn main()
    fn local(n: Int) -> Option<Int>
        if n > 0 then Some(n) else None
    end
    f = local
    m = {"a" => 1}
    _ = (f(1), m, helper.twice(1))
    io.print("%BODY%")
end
`

const bangHelper = `pub fn twice(n: Int) -> Option<Int>
    if n < 100 then Some(n * 2) else None
end
`

// runBang writes bangProgram with body as main's last line, and helper.nomi
// beside it, and runs it: the output and the run's error text.
func runBang(t *testing.T, body string) (string, string) {
	t.Helper()
	dir := t.TempDir()
	src := strings.Replace(bangProgram, `    io.print("%BODY%")`, body, 1)
	if err := os.WriteFile(filepath.Join(dir, "main.nomi"), []byte(src), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "helper.nomi"), []byte(bangHelper), 0o644); err != nil {
		t.Fatal(err)
	}
	p, err := vmhost.Load(filepath.Join(dir, "main.nomi"))
	if err != nil {
		t.Fatalf("%s: the front end rejects the program: %v", body, err)
	}
	var out bytes.Buffer
	runErr := p.Run(context.Background(), &out, nil, false)
	if runErr == nil {
		return out.String(), ""
	}
	return out.String(), runErr.Error()
}

// bodyLine is the line of main's last statement in bangProgram.
var bodyLine = strings.Count(bangProgram[:strings.Index(bangProgram, "%BODY%")], "\n") + 1

// A postfix `!` answers the Ok's or the Some's payload, over every kind of
// expression.
func TestUnwrap_EveryFormAnswersThePayload(t *testing.T) {
	cases := []struct{ body, want string }{
		{`    io.print("${must half(10)}")`, "5\n"},
		{`    io.print("${must local(5)}")`, "5\n"},
		{`    io.print("${must f(6)}")`, "6\n"},
		{`    io.print("${must helper.twice(7)}")`, "14\n"},
		{`    io.print("${must Int.scan("9")}")`, "9\n"},
		{`    io.print("${must first([10])} ${must first<Int>([11])}")`, "10 11\n"},
		{`    io.print("${must Map.get(m, "a")}")`, "1\n"},
		{`    io.print("${"12" |> must String.to_int() |> Int.abs()}")`, "12\n"},
		{`    io.print("${Iter.map([2, 4], fn x -> must half(x)) |> Iter.to_list()}")`, "[1, 2]\n"},
		{`    io.print("${must User{name: "a", nickname: Some("b")}.nickname}")`, "b\n"},
		{`    io.print("${must (8 |> half()) + 1}")`, "5\n"},
		{`    found = local(3)
    io.print("${must found}")`, "3\n"},
	}
	for _, tc := range cases {
		out, errText := runBang(t, tc.body)
		if out != tc.want || errText != "" {
			t.Errorf("%s: output %q, error %q; want %q", tc.body, out, errText, tc.want)
		}
	}
}

// A failed `!` traps at its line, naming the expression as written: an Err
// shows the error by Display when its type has one and by Debug otherwise,
// and a None says it found nothing.
func TestUnwrap_FailureTrapText(t *testing.T) {
	cases := []struct{ body, want string }{
		{`    io.print("${must half(3)}")`, "`half(3)` failed: 3 is odd"},
		{`    io.print("${must oops(-1)}")`, "`oops(-1)` failed: Oops{code: -1}"},
		{`    io.print("${must nice(-1)}")`, "`nice(-1)` failed: nice: too small"},
		{`    io.print("${must local(0)}")`, "`local(0)` found nothing"},
		{`    io.print("${must f(-2)}")`, "`f(-2)` found nothing"},
		{`    io.print("${must helper.twice(200)}")`, "`helper.twice(200)` found nothing"},
		{`    io.print("${must Map.get(m, "z")}")`, "`Map.get(m, \"z\")` found nothing"},
		{`    io.print("${"abc" |> must String.to_int()}")`, "`\"abc\" |> String.to_int()` found nothing"},
		{`    io.print("${must User{name: "a", nickname: None}.nickname}")`, "`User{name: \"a\", nickname: None}.nickname` found nothing"},
		{`    io.print("${must (9 |> half()) + 1}")`, "`(9 |> half())` failed: 9 is odd"},
		{`    io.print("${must pick(User{name: "a", nickname: None}, .Red, (1, "x"), 'q', 1.50d, 2.5, True, "a long string")}")`,
			"`pick(User{name: \"a\", nickname: None}, .Red, (1, \"x\"), 'q', 1...` found nothing"},
	}
	for _, tc := range cases {
		out, errText := runBang(t, tc.body)
		want := "line " + itoa(bodyLine) + ": " + tc.want
		if out != "" || errText != want {
			t.Errorf("%s:\n  output %q\n  error  %q\n  want   %q", tc.body, out, errText, want)
		}
	}
}

func itoa(n int) string {
	var b []byte
	for n > 0 || len(b) == 0 {
		b = append([]byte{byte('0' + n%10)}, b...)
		n /= 10
	}
	return string(b)
}
