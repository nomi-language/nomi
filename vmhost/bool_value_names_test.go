package vmhost_test

import "testing"

// A value that holds a Bool, or a function that returns Bool, may be named
// with a `?` (spec §2 *Naming Conventions*), and the program lowers and
// runs with it in every place a value is named: a binding, a parameter and
// its named argument, a struct field built, punned, read, updated, matched
// and taken by its accessor, a variant's field, a lambda's parameter, a
// `once` and a binding of a predicate function. Derived equality and the
// rendering show the field as written, and a derived ToJson and FromJson
// key it as written, `?` included.
func TestRun_BoolValueNamesEndInAQuestionMark(t *testing.T) {
	out := runOutput(t, `import
    std::io
    std::json.{FromJson, Json, ToJson}
end

struct User
    name:   String
    admin?: Bool
end

derive Equatable for User
derive ToJson for User
derive FromJson for User

enum Door
    Gate {open?: Bool}
end

once verbose?: Bool = False

fn greet(user: User, loud?: Bool = False) -> String
    if loud? then "HI ${user.name}" else "hi ${user.name}"
end

fn keep(xs: List<Int>, pick?: (Int) -> Bool) -> List<Int>
    xs |> Iter.filter(pick?) |> Iter.to_list()
end

fn hit?(x: Int, y: Int) -> Bool
    near_x? = x > -50 and x < 50
    near_y? = y > -30 and y < 30

    near_x? and near_y?
end

fn main()
    admin? = True
    ada = User{name: "Ada", admin?:}
    bob = User{name: "Bob", admin?: False}
    io.print(ada.admin?)
    io.print(greet(ada, loud?: True))
    User{admin?:, ..} = bob
    io.print(admin?)
    promoted = {..bob, admin?: True}
    io.print(promoted == User{name: "Bob", admin?: True})
    io.inspect(promoted)
    even? = fn n: Int -> Int.remainder(n, 2) == 0
    io.print(even?(4))
    io.inspect(keep([1, 2, 3, 4], even?))
    io.print([True, False, True] |> Iter.filter(fn on? -> on?) |> Iter.count())
    io.print(verbose?)
    io.print(hit?(10, 10))
    io.print([ada, bob] |> Iter.filter(fn u -> u.admin?) |> Iter.count())

    case Door.Gate{open?: True}
        .Gate{open?:} -> io.print(open?)
    end

    io.print(Json.encode(ToJson.to_json(ada)))
    io.inspect(Json.decode_as<User>(`+"`"+`{"name": "Cy", "admin?": true}`+"`"+`))
    io.inspect({ok?: True, n: 1})
end
`)
	want := `True
HI Ada
False
True
User{name: "Bob", admin?: True}
True
[2, 4]
2
False
True
1
True
{"name":"Ada","admin?":true}
Ok(User{name: "Cy", admin?: True})
{n: 1, ok?: True}
`
	if out != want {
		t.Errorf("output:\n%s\nwant:\n%s", out, want)
	}
}
