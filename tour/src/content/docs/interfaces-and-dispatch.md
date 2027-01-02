---
title: "Interfaces & Dispatch"
description: "Declare an interface, implement it for your types, and call its functions. Defaults, Debug and Display, derives, generic bounds and operators."
---

An `interface` lists functions that a type must provide. A type provides them in
an `impl Interface for Type` block. This chapter covers declaring and
implementing an interface, the interfaces that come with Nomi, having the
compiler write an impl with `derive`, and how the compiler chooses which impl a
call runs.

## Defining and implementing an interface

```nomi-run
import std::io

interface Speech
    fn speak(animal: self) -> String
end

struct Dog
    name: String
end

impl Speech for Dog
    fn speak(d: Dog) -> String
        "${d.name} says woof"
    end
end

struct Cat
    name: String
end

impl Speech for Cat
    fn speak(c: Cat) -> String
        "${c.name} says meow"
    end
end

fn main()
    io.print(Dog.speak(Dog{name: "Rex"}))
    io.print(Cat.speak(Cat{name: "Whiskers"}))
end
```
<!-- expect
Rex says woof
Whiskers says meow
-->

In the interface, `self` is a type. It stands for whichever type implements
the interface: `Dog` in one impl, `Cat` in the other. It is not a value or a
hidden parameter.

Each impl writes its own type in place of `self`. That parameter's name doesn't
have to match: the interface says `animal`, and the impls say `d` and `c`.
Every other parameter keeps the interface's name, since a caller can pass it by
name.

## Qualified call shapes

You call an interface function through a type or an interface, never bare as
`speak(rex)`:

- `Dog.speak(rex)` names the type. This is the usual form.
- `Speech.speak(rex)` names the interface, and runs the impl of `rex`'s type. Use
  it in code that knows only the interface, or when a type implements two
  interfaces that each have a `speak`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- Where a type implements two interfaces that both declare `speak`,
  `Dog.speak(rex)` is an error that asks for the interface's name.
- A type's own function can't share a name with a function one of its
  interface impls writes, since Nomi doesn't overload.
- An impl that doesn't read a parameter puts an underscore before its name:
  `_style` for one the interface calls `style`. Callers still name it `style`.

Spec: [Function Name Collisions](/spec/interfaces-implementations-and-derive/#function-name-collisions),
[Matching an impl to its interface](/spec/interfaces-implementations-and-derive/#matching-an-impl-to-its-interface).

</div>

## Universal `Debug`

[`Debug`](/reference/debug/) is the text that `dbg` shows, and the only interface
every type has automatically. So `dbg` shows any value, including those of types
you declare. To show a type differently, write `impl Debug for Type`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A password, an API key or a token belongs in a
  [`Secret`](/reference/secret/), which shows as `Secret(<hidden>)` and has no
  `Display`.
- An `opaque` type, which hides what it holds from other files, shows only its
  name: `<opaque Token>`.
- A function shows as `<function>`, a lazy `Iter` chain as `<iter>` and a
  task as `<task>`.
- An `impl Display` that interpolates its own argument, `"${value}"`, would
  call itself forever and is a compile error.

Spec: [Display and Debug](/spec/interfaces-implementations-and-derive/#display-and-debug).

</div>

## Opting in to `Display`

[`io.print`](/reference/io/#ioprint) needs a different interface,
[`Display`](/reference/display/). `Display` is the text you show to users, and
your types don't get it automatically. Write an `impl Display for Type`
block with a `to_string` function:

```nomi-run
import std::io

struct User
    name: String
    age:  Int
end

impl Display for User
    fn to_string(u: User) -> String
        "${u.name} (${u.age})"
    end
end

fn main()
    io.print(User{name: "Alice", age: 30})
end
```
<!-- expect
Alice (30)
-->

`"${user}"` uses `Display` too, and is an error for a type that has none.

## Interfaces as types

An interface is also a type. A function that works with any implementor takes the
interface as its parameter's type:

```nomi-run
import std::io

interface Speech
    fn speak(animal: self) -> String
end

struct Dog
    name: String
end

struct Cat
    name: String
end

impl Speech for Dog
    fn speak(d: Dog) -> String
        "${d.name} says woof"
    end
end

impl Speech for Cat
    fn speak(c: Cat) -> String
        "${c.name} says meow"
    end
end

fn main()
    pets: List<Speech> = [Dog{name: "Rex"}, Cat{name: "Whiskers"}]
    Iter.each(pets, introduce)
end

fn introduce(pet: Speech)
    io.print("Meet the pet: ${Speech.speak(pet)}")
end
```
<!-- expect
Meet the pet: Rex says woof
Meet the pet: Whiskers says meow
-->

Inside `introduce`, `pet` is called through the interface's name, and each call
runs the impl of the value it was given. The annotation `List<Speech>` lets one
list hold both types.

A `List<Dog>` passes where a `List<Speech>` is expected, since each `Dog` is a
`Speech`. The spec lists which other types
[convert this way](/spec/type-relations/#covariant-conversion).

A value used through two interfaces takes both, joined with `and`:
`fn show(pet: Speech and Display) -> String`.

Having the right fields is not enough to pass. A parameter of type
`{x: Int, y: Int}` accepts only an anonymous struct with exactly those fields,
never a `Point` that happens to have them. To share behavior across types,
declare an interface, and have each type implement it.

Spec: [Interface values](/spec/interfaces-implementations-and-derive/#interface-values),
[Interface conjunctions](/spec/interfaces-implementations-and-derive/#interface-conjunctions).

## Default functions

A function in an interface can have a body. That body is the default: every
type that implements the interface gets it, and the impl doesn't write it.
An impl must write every function that has no body.

A type can't replace a default unless the interface marks it `open`:

```nomi-run
import std::io

interface Labeled
    fn label(value: self) -> String

    // No `open`: an impl can't replace this.
    fn shout(value: self) -> String
        "${label(value)}!"
    end

    // `open`: an impl may replace this.
    open fn brief(value: self) -> String
        label(value)
    end
end

struct User
    name: String
end

impl Labeled for User
    fn label(u: User) -> String
        u.name
    end

    fn brief(u: User) -> String
        "user:${u.name}"
    end
end

fn main()
    alice = User{name: "Alice"}
    io.print(User.label(alice))
    io.print(User.shout(alice))
    io.print(User.brief(alice))
end
```
<!-- expect
Alice
Alice!
user:Alice
-->

A default without `open` behaves the same for every type, so code that calls
it knows what it does.

Inside a default, a bare call such as `label(value)` calls another function of
the same interface. The functions of a type's body or an `impl` block can call
each other by their bare names too. Everywhere else, write the qualifier.

### Defaults that need another interface

A default runs for every type that implements the interface, so its body can
only use what all of those types have: the interface's own functions, and
`Debug`. To use another interface, add `where self:` and its name to that
default. A type that implements the other interface gets the default, and a type
that doesn't must write the function itself:

```nomi-run
import std::io

interface Scale
    fn unit(value: self) -> String

    fn format(value: self) -> String where self: Display
        "${value} ${unit(value)}"
    end
end

type Grams Int end

impl Display for Grams
    fn to_string(Grams(n)) -> String
        "${n}"
    end
end

impl Scale for Grams
    fn unit(_g: Grams) -> String
        "g"
    end
end

fn main()
    io.print(Scale.format(Grams(250)))
end
```
<!-- expect
250 g
-->

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- Writing a default that is not `open` in an impl is an error:
  `` 'shout' is a final default on interface 'Labeled'; mark it `open` on the interface to allow overriding ``.
- Interface functions don't take `pub`. They are visible wherever the
  interface is.
- An interface whose functions all have defaults is implemented with an
  empty `impl Labeled for User`, no body needed.
- A function with no `self` that belongs with the interface goes in an
  `impl Labeled` block and is called `Labeled.name(...)`.
- A default bounded by `where self: Distinct<Decimal>` serves every distinct
  type over `Decimal`
  ([Defaults over distinct types](/spec/interfaces-implementations-and-derive/#defaults-over-distinct-types)).

Spec: [Item kinds](/spec/interfaces-implementations-and-derive/#item-kinds),
[Implementations](/spec/interfaces-implementations-and-derive/#implementations).

</div>

## Deriving impls

`derive Interface for Type` asks Nomi to write the impl for you. The impl it
writes works field by field, or variant by variant. You can derive:

- `Comparable`, for `<`, `>` and `Iter.sort`.
- `Variants`, to list every variant of an enum whose variants carry no data.
- `ToJson` and `FromJson`, to convert to and from JSON
  ([JSON & Dynamic](/json-and-dynamic/#your-own-types-as-json)).
- `Display` and `Debug`. Most types write `Display` by hand, since text for
  users rarely matches the fields one for one.
- `Equatable` and `Hashable`, which your types already have.

### Structural equality

Values of your own types compare with `==` with no impl or derive: they are
equal when their fields are equal. They can be `Map` keys and `Set` items, and
`p in [q]` works on them. Function values are the exception; they have no
equality.

```nomi-run
struct Point
    x: Int
    y: Int
end

fn main()
    dbg Point{x: 1, y: 2} == Point{x: 1, y: 2}
    dbg Point{x: 1, y: 2} == Point{x: 1, y: 3}
    dbg {Point{x: 1, y: 2} => "home"}
end
```
<!-- expect
dbg line 7: Point{x: 1, y: 2} == Point{x: 1, y: 2} = True
dbg line 8: Point{x: 1, y: 2} == Point{x: 1, y: 3} = False
dbg line 9: {Point{x: 1, y: 2} => "home"} = {Point{x: 1, y: 2} => "home"}
-->

Write an `impl Equatable for Type` only for an equality of your own. It replaces
the built-in `==` for that type. `DateTime` has one, which compares the moment:
the same moment in two time zones is `==`.

### Ordering

There is no built-in `<` for your types. Nomi can't guess whether a `Point`
should order by `x`, by `y`, or by distance from the origin, so `<` on your
own type without a `Comparable` impl is a compile error. `derive Comparable`
compares the first field, then the next field if those are equal, and so on:

```nomi-run
struct Version
    major: Int
    minor: Int
end

derive Comparable for Version

fn main()
    dbg Version{major: 1, minor: 9} < Version{major: 1, minor: 10}
    dbg Version{major: 2, minor: 0} < Version{major: 1, minor: 10}
    dbg Version.max(Version{major: 1, minor: 9}, Version{major: 1, minor: 10})
end
```
<!-- expect
dbg line 9: Version{major: 1, minor: 9} < Version{major: 1, minor: 10} = True
dbg line 10: Version{major: 2, minor: 0} < Version{major: 1, minor: 10} = False
dbg line 11: Version.max(Version{major: 1, minor: 9}, Version{major: 1, minor: 10}) = Version{major: 1, minor: 10}
-->

Every `Comparable` type also has `min`, `max` and `clamp`, as `Version.max`
shows. On an enum, `derive Comparable` ranks the variants in the order they are
declared, which suits severity levels and priorities.

Most of your types shouldn't implement [`Comparable`](/reference/comparable/)
at all. A `User` or an `Order` has no single natural order, and a derived one
changes whenever someone reorders the fields. Choose the order where you sort,
with [`Iter.sort_by`](/reference/iter/#itersort_by) and the field to sort on:

```nomi-run
struct User
    name: String
    age:  Int
end

fn main()
    users = [User{name: "Cara", age: 35}, User{name: "Ann", age: 41}]
    sorted = Iter.sort_by(users, fn user -> user.name)

    dbg sorted
end
```
<!-- expect
dbg line 10: sorted = [User{name: "Ann", age: 41}, User{name: "Cara", age: 35}]
-->

A tuple key sorts by several fields, and
[`Reverse.of`](/reference/reverse/), from `std::reverse`, around a key puts
the largest first:
`Iter.sort_by(users, fn u -> (Reverse.of(u.age), u.name))`.
[`Iter.sort_with`](/reference/iter/#itersort_with) takes a function that
compares two values. So when the compiler says a type has no `Comparable`
impl, the fix is usually `sort_by`, not the derive.

### Listing an enum's variants

`derive Variants` gives an enum whose variants carry no data a `variants()`
function. It returns every variant in a `List`, in the order they are
declared:

```nomi-run
enum Coin
    Penny
    Nickel
    Dime
    Quarter
end

derive Variants for Coin

fn main()
    dbg Coin.variants()
end
```
<!-- expect
dbg line 11: Coin.variants() = [Penny, Nickel, Dime, Quarter]
-->

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A derive sits in the same file as its type.
- Each field's type must implement the interface. `derive Comparable for
  Outer` with a field of type `Inner` needs `Inner` to implement `Comparable`
  too.
- On an enum, `derive Comparable` compares what variants carry only between two
  values of the same variant.
- Some derives take options after `with`, as the JSON derives do to rename
  fields. There is no derive you write yourself.
- A derive beside a hand-written impl of the same interface is an error.
  So is `derive Hashable` beside a hand-written `Equatable`.

Spec: [Derive](/spec/interfaces-implementations-and-derive/#derive),
[Derivable interfaces](/spec/interfaces-implementations-and-derive/#derivable-interfaces).

</div>

## Interface-bounded generics

[Generics](/generics/#bounds-with-where) showed bounds such as
`where T: Comparable`. A bound can name an interface you declare, and it can
mention another type parameter. That links two type parameters without making
them the same type:

```nomi-run
interface StepBy<S>
    fn step_by(value: self, step: S) -> self
end

type Counter Int end

impl StepBy<Int> for Counter
    fn step_by(value: Counter, step: Int) -> Counter
        Counter(n) = value
        Counter(n + step)
    end
end

fn main()
    dbg advance(Counter(10), 5)
end

fn advance<T, S>(value: T, step: S) -> T where T: StepBy<S>
    T.step_by(value, step)
end
```
<!-- expect
dbg line 15: advance(Counter(10), 5) = Counter(15)
-->

`advance<T, S>` has two type parameters. The bound `where T: StepBy<S>` says
`T` must be able to step by an `S`. In this call, `T` is `Counter` and `S` is
`Int`. Inside `advance`, `T.step_by` calls the impl for whatever type `T` is.

A type's declaration and a derive can have a `where` clause too:

```nomi
struct Span<T> where T: Comparable
    start: T
    stop:  T
end

struct Box<T>
    value: T
end

derive Display for Box<T> where T: Display
```

A bound on a type declaration holds in every impl of that type, so an
impl for `Span<T>` can compare `start` and `stop` without its own `where`. A
bound on a derive or a function applies to that one declaration. A function in an
interface can have a `where` clause and type parameters of its own.

Spec: [Bounds and dispatch in generic code](/spec/interfaces-implementations-and-derive/#bounds-and-dispatch-in-generic-code).

## Operators that dispatch

Some operators call interface functions:

- `==` uses the type's [`Equatable`](/reference/equatable/) when you wrote one, and
  compares the fields otherwise.
- `<`, `>` and the other comparisons use [`Comparable`](/reference/comparable/).
- `+`, `-`, `*` and `/` use [`Add`](/reference/add/),
  [`Subtract`](/reference/subtract/), [`Multiply`](/reference/multiply/)
  and [`Divide`](/reference/divide/).

The arithmetic interfaces take two type parameters: the type of the right-hand
side, and the type of the result. So adding to a `Day` can take a number of
`Days` and give a `Day`:

```nomi-run
type Day Int end
type Days Int end

impl Add<Days, Day> for Day
    fn add(lhs: Day, rhs: Days) -> Day
        Day(day) = lhs
        Days(count) = rhs
        Day(day + count)
    end
end

fn main()
    dbg Day(10) + Days(4)
end
```
<!-- expect
dbg line 13: Day(10) + Days(4) = Day(14)
-->

A generic function uses an operator through a bound: `where T: Add<T, T>` lets it
add two values of type `T`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The bitwise operators dispatch the same way: `&&&` through `BitwiseAnd`,
  `|||` through `BitwiseOr`, and so on.
- [`Remainder`](/reference/remainder/) has no operator. Its function is
  called by name, as in `Int.remainder(a, b)`.
- A type with a `+` over its own values can implement `Summable`, whose
  `empty_sum()` is the sum of nothing. `Iter.sum` needs both.
- One type may implement an operator several times, told apart by the
  right-hand type: `Instant - Duration` is an `Instant` and
  `Instant - Instant` a `Duration`.

Spec: [Operators through interfaces](/spec/expressions/#operators-through-interfaces),
[Bitwise operators](/spec/expressions/#bitwise-operators).

</div>

## One impl per type and interface

A type can implement an interface only once in a whole program. Two
`impl Display for User` blocks are a compile error, wherever they are. An impl
must be in the package that declares the interface or the type, as
[Modules & Imports](/modules-and-imports/#the-orphan-rule) explains.

A generic interface is different: a type may implement it once for each set of
type arguments, and the argument's type picks the impl at each call. `String`
implements `Contains<String>` and `Contains<Codepoint>`, so
`String.contains?(s, "x")` and `String.contains?(s, '-')` run different impls.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- Two impls may not overlap. A generic `impl Holds<T> for Wrap<T>` covers
  every `Holds<Int>`, so another impl at `Int` beside it is an error.
- An impl is part of the program once its file is imported anywhere, and
  then it applies in every file.
- Two types with the same name in different files are different types, so
  each can have its own `Display`.

Spec: [Several instantiations for one type](/spec/interfaces-implementations-and-derive/#several-instantiations-for-one-type),
[Foreign Types](/spec/interfaces-implementations-and-derive/#foreign-types).

</div>

## See it in action

<div class="tour-examples">
<a href="/examples/clock/"><span class="tour-example-name">Clock</span><span class="tour-example-what">A time of day that wraps around.</span></a>
<a href="/examples/rational-numbers/"><span class="tour-example-name">Rational Numbers</span><span class="tour-example-what">Fractions kept in lowest terms.</span></a>
<a href="/examples/allergies/"><span class="tour-example-name">Allergies</span><span class="tour-example-what">Decode a score into allergens.</span></a>
</div>

<a class="tour-examples-all" href="/examples/?chapter=interfaces-and-dispatch">Every example that uses Interfaces &amp; Dispatch</a>

[Typed Literals](/typed-literals/) is next. It shows how a type turns a string
literal such as `Date"2026-05-04"` into a checked value, through an
interface it implements.
