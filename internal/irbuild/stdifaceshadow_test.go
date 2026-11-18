package irbuild

import "testing"

// `impl calendar.DateParts for Q` in a file that declares its own
// `interface DateParts` implements std's interface, named through its
// module, and its impls are filed apart from the local interface's, so both
// impls for Q are called. The impl used to resolve its interface by the bare
// name, the local one, and was refused.
func TestIRStdIface_AQualifiedImplBesideALocalInterfaceOfItsName(t *testing.T) {
	verifyLambdaProgram(t, `import
    std::calendar
    std::io
end

interface DateParts
    fn year(value: self) -> Int
end

struct Q
    y: Int
end

impl DateParts for Q
    fn year(q: Q) -> Int
        q.y + 1000
    end
end

impl calendar.DateParts for Q
    fn year(q: Q) -> Int
        q.y
    end

    fn month(q: Q) -> Int
        q.y
    end

    fn day(q: Q) -> Int
        q.y
    end
end

fn main()
    io.print(Int.to_string(calendar.DateParts.year(Q{y: 7})))
    io.print(Int.to_string(DateParts.year(Q{y: 7})))
end
`, "7\n1007\n")
}

// A record's JSON in a file that declares its own `interface ToJson`, with
// impls of it beside std's, is std's: the builder's `ToJson.to_json_field`
// and `ToJson.to_json` calls on the fields name std's interface by their
// records, never by the spelling the file binds to its own, and the default
// `to_json_field` calls std's impl. The calls used to be resolved by the
// bare name, the file's interface, and were refused.
func TestIRStdIface_RecordJsonBesideALocalToJson(t *testing.T) {
	verifyLambdaProgram(t, `import
    std::io
    std::json
    std::json.Json
end

interface ToJson
    fn to_json(value: self) -> Json
end

struct User
    name: String
end

impl json.ToJson for User
    fn to_json(u: User) -> Json
        Json.Obj{"name" => Json.String(u.name)}
    end
end

impl ToJson for User
    fn to_json(u: User) -> Json
        Json.String("local ${u.name}")
    end
end

impl ToJson for Int
    fn to_json(n: Int) -> Json
        Json.String("local ${n}")
    end
end

fn main()
    io.print(Json.encode_as({user: User{name: "a"}, n: 1}))
    io.print(Json.encode_as({n: 2, m: Some(3), user: Some(User{name: "e"})}))
    io.print(Json.encode_as(User{name: "d"}))
    io.print(Json.encode(json.ToJson.to_json(User{name: "b"})))
    io.print(Json.encode(ToJson.to_json(User{name: "c"})))
    io.print(Json.encode(ToJson.to_json(4)))
end
`, "{\"n\":1,\"user\":{\"name\":\"a\"}}\n{\"m\":3,\"n\":2,\"user\":{\"name\":\"e\"}}\n{\"name\":\"d\"}\n{\"name\":\"b\"}\n\"local c\"\n\"local 4\"\n")
}

// A record decoded in a file that declares its own `interface FromJson`,
// with an impl of it beside std's for the field's type, reads the field by
// std's impl, which the builder's `F.from_json` call names by its record.
// Both impls declaring `from_json` for the type used to leave the call
// naming none, and it was refused.
func TestIRStdIface_RecordFromJsonBesideALocalFromJson(t *testing.T) {
	verifyLambdaProgram(t, `import
    std::io
    std::json
    std::json.Json
end

interface FromJson
    fn from_json(text: String) -> self
end

struct User
    name: String
end

impl json.FromJson for User
    fn from_json(json: Json) -> Result<User, Json.ShapeError>
        case json
            Json.Obj(fields) ->
                case Map.get(fields, "name")
                    Some(Json.String(name)) -> Ok(User{name:})
                    _                       -> Ok(User{name: "?"})
                end

            _ ->
                Ok(User{name: "??"})
        end
    end
end

impl FromJson for User
    fn from_json(text: String) -> User
        User{name: "local ${text}"}
    end
end

fn main()
    case Json.decode_as<{user: User, n: Int}>(`+"`"+`{"user":{"name":"a"},"n":1}`+"`"+`)
        Ok(r)  -> io.print("${r.user.name} ${r.n}")
        Err(_) -> io.print("error")
    end

    io.print(FromJson.from_json<User>("b").name)
end
`, "a 1\nlocal b\n")
}

// An assertion subject's `failure` is std's Assertable impl in a file that
// declares its own `interface Assertable` with an impl for the type: the
// builder reads std's impls under the key the file files them under
// (stdIfaceImplKey). It used to take the file's own impl, whose
// `Maybe<String>` the VM refused.
func TestIRStdIface_AssertableBesideALocalAssertable(t *testing.T) {
	verifyLambdaProgram(t, `import
    std::assertions
    std::assertions.AssertionDetails
    std::io
    std::testing
end

interface Assertable
    fn failure(value: self) -> Maybe<String>
end

struct Check
    ok: Bool
end

impl assertions.Assertable for Check
    fn failure(c: Check) -> Maybe<AssertionDetails>
        if c.ok then
            None
        else
            Some(AssertionDetails{reason: "std failure"})
        end
    end
end

impl Assertable for Check
    fn failure(c: Check) -> Maybe<String>
        if c.ok then Some("local failure") else None
    end
end

fn main()
    io.print(Result.is_ok(testing.check(Check{ok: True})))
    io.print(Result.is_ok(testing.check(Check{ok: False})))
    io.print(Assertable.failure(Check{ok: True}))
end
`, "True\nFalse\nSome(local failure)\n")
}
