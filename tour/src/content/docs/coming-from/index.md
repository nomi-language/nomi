---
title: Coming from another language
description: How the ideas of a language you know look in Nomi, and a page for each language.
---

Pick the language you know best. Its page says what carries over and what Nomi
does not have, gives the Nomi form of what you would write, and shows one
program written in both languages. The pages take the same subjects in the same
order.

**[Rust](/coming-from/rust/).** Enums with payloads, exhaustive matching, `Result`,
trait impls, bounded generics and `derive` carry over, and a trait is an
`interface`. There is no ownership, no `mut`, no `value.method()` call and no
macros.

**[Go](/coming-from/go/).** Errors as values, structs, interfaces, one formatter,
cheap tasks and a single executable carry over. Values never change, `try`
passes an error up, a type says which interfaces it implements, and streams
and actors stand where channels would.

**[Elixir](/coming-from/elixir/).** Immutable data, pipes, pattern matching and
functions called through their module carry over. Types are static, an `enum`
variant stands where an atom or a tagged tuple would, `Iter` does the work of
`Enum` and `Stream`, and an `Actor` that of a `GenServer`. Nothing supervises
a task.

**[TypeScript](/coming-from/typescript/).** Static types with inference for locals,
generics, lambdas and `${...}` interpolation carry over, and a discriminated
union is an `enum`. Nothing is `null` or `undefined`, a failure is a `Result`
rather than a thrown error, and `Int`, `Float` and `Decimal` are separate
types.

**[Python](/coming-from/python/).** Little punctuation, named arguments with
defaults, tuples you unpack and first-class functions carry over. Every type
is checked before the program runs, a block ends with `end`, values never
change, and a failure is a value the function returns.

**[Kotlin](/coming-from/kotlin/).** `val` bindings, data classes, sealed hierarchies
with an exhaustive `when`, named arguments with defaults and structured
concurrency carry over. A nullable type is an `Option`, errors are values, and
there are no methods or extension functions.

**[Swift](/coming-from/swift/).** Value types, enums with associated values,
optionals that must be handled, protocols a type adopts by saying so and the
leading dot of `.small` carry over. Every value is immutable, a function that
`throws` returns a `Result` instead, and there are no methods to call on a
value.

**[Ruby](/coming-from/ruby/).** The last expression as the result, `Enumerable`
chains, `=>` in a hash and `case`/`in` patterns carry over. Types are checked
before the program runs, values never change, there are no methods to call on a
value, and a class is never reopened.

The [Language Tour](/tour/) covers the whole language in order, and the
[Cheat Sheet](/cheat-sheet/) lists the rules most often written wrong.
