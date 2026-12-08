package vmhost_test

import "testing"

// A struct pattern that ends in `..` leaves the fields it does not name
// untested, and a variant's name alone matches it whatever its fields
// hold: in a case arm, a binding, a parameter, a lambda's parameter, an
// `is` test and a nested pattern, the program runs as written.
func TestRun_StructPatternRest(t *testing.T) {
	out := runOutput(t, `import std::io

struct User
    name: String
    age: Int
    email: String
end

enum Pay
    Paid {total: Int, at: Int}
    Owed {amount: Int}
end

fn age_of(User{age:, ..}) -> Int
    age
end

fn describe(pay: Pay) -> String
    case pay
        .Paid{total:, ..} when total > 10 -> "big ${total}"
        .Paid                              -> "paid"
        .Owed{..}                          -> "owed"
    end
end

fn main()
    user = User{name: "Ada", age: 36, email: "ada@example.com"}
    User{name:, ..} = user
    {email:, ..} = user
    first = fn (User{name: n, ..}) -> n
    io.print(name)
    io.print(email)
    io.print("${age_of(user)}")
    io.print(first(user))
    io.print(describe(.Paid{total: 20, at: 1}))
    io.print(describe(.Paid{total: 5, at: 2}))
    io.print(describe(.Owed{amount: 3}))
    io.print("${Pay.Paid{total: 1, at: 9} is .Paid{at: 9, ..}}")
    io.print("${Some(user) is Some(User{age: 36, ..})}")
end
`)
	want := "Ada\nada@example.com\n36\nAda\nbig 20\npaid\nowed\nTrue\nTrue\n"
	if out != want {
		t.Fatalf("got:\n%s\nwant:\n%s", out, want)
	}
}
