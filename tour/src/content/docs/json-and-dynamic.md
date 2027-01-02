---
title: "JSON & Dynamic"
description: "Encode and decode JSON with std::json, through your own types or the Json value, read CSV, XML and TOML, and read a value whose shape is known only at run time with Dynamic."
---

[`std::json`](/reference/json/) reads JSON into your own types and writes them
back as JSON. Most programs need nothing else on this page.

## Your own types as JSON

`derive ToJson` and `derive FromJson` write the conversions for a type, field
by field. Options after `with` rename the fields:

```nomi-run
import std::json.{FromJson, Json, ToJson}

struct User
    first_name: String
    age:        Int
end

derive ToJson for User with ToJson.Options{rename_all: Json.Case.Camel}
derive FromJson for User with FromJson.Options{rename_all: Json.Case.Camel}

fn main() -> Result<Unit, Json.Error>
    text = Json.encode_as(User{first_name: "Ada", age: 36})
    dbg text

    user: User = try Json.decode_as(text)
    dbg user

    Ok(Unit)
end
```
<!-- expect
dbg line 13: text = "{\"firstName\":\"Ada\",\"age\":36}"
dbg line 16: user = User{first_name: "Ada", age: 36}
-->

`Json.encode_as` turns a value into JSON text, and `Json.decode_as` reads it
back. `decode_as` needs to know which type to read. Say it with an annotation,
`user: User`, or on the call, `Json.decode_as<User>(text)`.
[`std::json`](/reference/json/) has the other options, and how enums and
`Option` fields map to JSON.

A shape used in one place needs no struct. Write its fields in braces, and
the field names are the keys:

```nomi-run
import
    std::io
    std::json.Json
end

fn main()
    io.print(Json.encode_as({error: "no todo 99"}))
    io.print(Json.decode_as<{title: String, order: Option<Int>}>(`{"title": "milk"}`))
    io.print(Json.decode_as<List<{age: Int}>>(`[{"age": 36}, {"age": "unknown"}]`))
end
```
<!-- expect
{"error":"no todo 99"}
Ok({order: None, title: milk})
Err([1].age: expected Int, got string)
-->

A missing `Option` field reads as `None`. When the JSON doesn't fit the type,
the error says where, here the `age` of entry 1. A field that must tell a
missing key from a `null`, as a PATCH request needs, is a
[`Presence`](/reference/presence/).

## The Json value

`Json.decode` reads JSON text into a [`Json`](/reference/json/#enum-json), an
enum with a variant for each kind of JSON value. Match on it with `case` when
the shape varies, or when you need only a part of a document:

```nomi-run
import
    std::io
    std::json.Json
end

fn main()
    [`"hi"`, "42", "[1, 2, 3]", `{"name": "Ada", "age": 36}`, "null", "{"]
    |> Iter.each(fn text ->
        case Json.decode(text)
            Ok(jv) -> io.print(describe(jv))
            Err(e) -> io.print("not JSON: ${e}")
        end
    end)
end

fn describe(jv: Json) -> String
    case jv
        .String(s)   -> "the text ${s}"
        .Int(n)      -> "the whole number ${n}"
        .Arr(items)  -> "a list of ${Iter.count(items)}"
        .Obj(fields) -> "an object with the keys ${Map.keys(fields) |> String.join(", ")}"
        _            -> Json.kind(jv)
    end
end
```
<!-- expect
the text hi
the whole number 42
a list of 3
an object with the keys age, name
null
not JSON: json decode error at line 1, col 2: unexpected end of input: incomplete JSON value
-->

A number with no fraction or exponent is an `Int`, exact at any size, and
any other number is a `Float`.

## CSV, XML and TOML

Std has modules for three other formats. An error in any of them names the
line and column:

- [`std::csv`](/reference/csv/) reads records, or rows whose fields are found
  by a header's column names.
- [`std::xml`](/reference/xml/) reads a document into a tree of elements.
- [`std::toml`](/reference/toml/) reads a configuration file. `Toml.decode_as`
  reads one into a type, as `Json.decode_as` does.

```nomi-run
import
    std::csv
    std::io
    std::toml.Toml
end

fn main()
    rows = must csv.decode_rows("name,age\nAda,36\nGrace,45\n")
    Iter.each(rows, fn row -> io.print(csv.Row.get(row, "age")))

    dbg Toml.decode_as<{name: String, port: Int}>("name = 'shop'\nport = 8080")
    dbg Toml.decode("port = = 80")
end
```
<!-- expect
Some(36)
Some(45)
dbg line 11: Toml.decode_as<{name: String, port: Int}>("name = 'shop'\nport = 8080") = Ok({name: "shop", port: 8080})
dbg line 12: Toml.decode("port = = 80") = Err(Toml.DecodeError{message: "expected value but found '=' instead", line: 1, col: 8, offset: 7})
-->

## Dynamic values

A [`Dynamic`](/reference/dynamic/) is a value whose type is not known when the
program is written. You will rarely need one. `Json.decode_as` reads any JSON
you can write a type for, and `case` on a `Json` handles the rest. Two things
are left for `Dynamic`: what a program's own
[`host fn`](/spec/host-declarations/) returns, and a value whose place in the
data is known only at run time, such as a setting a person names:

```nomi-run
import
    std::dynamic.{self, Dynamic}
    std::json.Json
end

fn main()
    config = must Json.decode(`{"server": {"host": "localhost", "port": 8080}}`)
    dbg int_setting(config, "server.port")
    dbg int_setting(config, "server.host")
end

fn int_setting(config: Json, path: String) -> Result<Int, dynamic.Error>
    Json.to_dynamic(config) |> try Dynamic.path(path) |> Dynamic.as_int()
end
```
<!-- expect
dbg line 8: int_setting(config, "server.port") = Ok(8080)
dbg line 9: int_setting(config, "server.host") = Err(Error{path: [], expected: "Int", got: "String"})
-->

`Dynamic.path` finds the value, and `Dynamic.as_int` checks that it is an
`Int`. Each function that reads a `Dynamic` returns a `Result`, whose error
says what was expected and what was there.

[HTTP](/http/) is next. It sends requests and serves them.
