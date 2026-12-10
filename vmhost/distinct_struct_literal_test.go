package vmhost_test

import "testing"

// A `type` over a struct built with the struct's braces, taken apart with
// them in a case arm and a binding, updated with a spread, at the top and
// one field down, and in a missing position of a map update, runs as the
// call form does: `Admin{name: "Ada"}` is `Admin(User{name: "Ada"})`.
func TestDistinctStructLiteral_BuildsMatchesAndUpdates(t *testing.T) {
	got := runSourceOutput(t, `import std::io

struct User
    name: String
    age: Int = 30
end

type Admin User end

struct Team
    lead: Admin
    size: Int
end

fn describe(a: Admin) -> String
    case a
        Admin{name: "Ada", ..} -> "the first"
        Admin{name:, age:} -> "${name}, ${age}"
    end
end

fn main()
    name = "Grace"
    ada = Admin{name: "Ada", age: 36}
    grace = Admin{name:}
    bea = {..ada, name: "Bea"}
    Admin{name: who, ..} = bea
    io.print(who)
    io.print(describe(ada))
    io.print(describe(grace))
    io.print(describe(bea))
    io.print("${ada == Admin(User{name: "Ada", age: 36})}")
    team = {..Team{lead: ada, size: 3}, lead: {.., age: 40}}
    io.print(describe(team.lead))
    Admin(u) = team.lead
    io.print("${u.age}")
    leads: Map<String, Admin> = {}
    more = {..leads, "x" => {.., name: "Xi"}}
    case Map.get(more, "x")
        Some(x) -> io.print(describe(x))
        None -> io.print("missing")
    end
end
`)
	const want = "Bea\nthe first\nGrace, 30\nBea, 36\nTrue\nthe first\n40\nXi, 30\n"
	if got != want {
		t.Fatalf("output %q, want %q", got, want)
	}
}
