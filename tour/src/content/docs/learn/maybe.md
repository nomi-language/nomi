---
title: "8. When something might be missing"
description: "First Steps, lesson 8: looking something up that might not be there, with Maybe."
---

A **map** connects keys to values, like a dictionary connects words to
their meanings. Write it with braces and `=>`:

```nomi-run
fn main()
    ages = {"Ada" => 36, "Bo" => 7}
    dbg Map.get(ages, "Ada")
    dbg Map.get(ages, "Cy")
    dbg Maybe.with_default(Map.get(ages, "Cy"), 0)
end
```
<!-- expect
dbg line 3: Map.get(ages, "Ada") = Some(36)
dbg line 4: Map.get(ages, "Cy") = None
dbg line 5: Maybe.with_default(Map.get(ages, "Cy"), 0) = 0
-->

Looking up `"Cy"` can't give back a number, because there is none. So
`Map.get` gives back a **Maybe**: `Some(36)` when the key is there, and
`None` when it isn't. Nomi makes you decide what happens when a value is
missing, so a program never stops by surprise.

The last line decides: `Maybe.with_default` takes a Maybe and a fallback,
and gives back the value inside a `Some`, or the fallback for `None`.
Cy isn't in the map, so it gives back the fallback, `0`.

## Your turn

`favorite_color` gives back a person's favorite color, or `"unknown"`.
Right now it uses an `if` that knows only Ada. Make it look the name up in
a map instead, `{"Ada" => "green", "Bo" => "blue"}`, so adding a person
means adding one entry.

```nomi-run lesson
fn favorite_color(name: String) -> String
    if name == "Ada" then "green" else "unknown"
end

// The checks below run when you press Check. You don't need to change them.
test "Ada likes green"
    assert favorite_color("Ada") == "green"
end

test "Bo likes blue"
    assert favorite_color("Bo") == "blue"
end

test "someone not in the map"
    assert favorite_color("Cy") == "unknown"
end
```

```nomi-hint
Name the map colors = {...}, look the name up with Map.get(colors, name),
and pass that to Maybe.with_default with "unknown" as the fallback.
```

```nomi-solution
fn favorite_color(name: String) -> String
    colors = {"Ada" => "green", "Bo" => "blue"}
    Maybe.with_default(Map.get(colors, name), "unknown")
end

// The checks below run when you press Check. You don't need to change them.
test "Ada likes green"
    assert favorite_color("Ada") == "green"
end

test "Bo likes blue"
    assert favorite_color("Bo") == "blue"
end

test "someone not in the map"
    assert favorite_color("Cy") == "unknown"
end
```
