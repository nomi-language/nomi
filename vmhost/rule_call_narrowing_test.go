package vmhost

import "testing"

// Spec §4 *Narrowing*: a call of a subtype's rule function on a binding
// narrows it to every subtype with that rule, in this file and in the file
// that declares the function, whether the call is direct, piped, through
// the module or under an alias. The program runs as written, with no
// `option_from`.
func TestNarrowing_ACallOfASubtypesRuleRuns(t *testing.T) {
	got := runProject(t, map[string]string{
		"mail.nomi": `pub fn email?(s: String) -> Bool
    String.contains?(s, "@")
end

pub subtype Email String
    when email?
end

pub fn send(to: Email) -> String
    "sent to ${to}"
end
`,
		"main.nomi": `import
    mail
    mail.{email? as valid?}
    std::io
end

fn even?(n: Int) -> Bool
    Int.remainder(n, 2) == 0
end

subtype Even Int
    when even?
end

subtype EvenPositive PositiveInt
    when even?
end

subtype Local String
    when mail.email?
end

fn half(n: Even) -> Int
    n / 2
end

fn quarter(n: EvenPositive) -> Int
    n / 4
end

fn local(s: Local) -> Int
    String.length(s)
end

fn halve(n: Int) -> Int
    if even?(n) then half(n) else n
end

fn piped(n: Int) -> Int
    if not n |> even?() then return n
    half(n)
end

fn quartered(n: Int) -> Int
    if n <= 0 then return 0
    if even?(n) then quarter(n) else n
end

fn deliver(s: String) -> String
    if mail.email?(s) then mail.send(s) else "no address"
end

fn measure(s: String) -> Int
    if valid?(s) then local(s) + String.length(mail.send(s)) else 0
end

fn main()
    io.print("${halve(10)} ${halve(7)} ${piped(6)} ${piped(5)}")
    io.print("${quartered(8)} ${quartered(7)} ${quartered(-4)}")
    io.print("${deliver("a@b")}, ${deliver("ab")}")
    io.print("${measure("a@b")} ${measure("ab")}")
end
`,
	})
	const want = "5 7 3 5\n2 7 0\nsent to a@b, no address\n14 0\n"
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}
