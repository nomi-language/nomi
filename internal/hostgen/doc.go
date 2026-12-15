// Package hostgen generates host-function adapters: Go source that calls a Go
// host function with rt values and no reflection. See nomi/hostadapt for the
// runtime half.
//
// Two inputs decide an adapter, and neither is restated:
//
//   - the Nomi `host fn` declaration, which says what the operands and the
//     result are (a Shape per position, with the declared struct identities);
//   - the Go function the binding table names, whose reflect.Type says what
//     the Go side takes and returns: the stdlib's tables
//     (internal/hostgen/stdtable) link each function into the generator.
//
// The generator pairs the two position by position under the projection
// rows below and refuses, by binding name, any pair it cannot convert. A
// refusal fails generation, so an unadaptable binding is a build-time error
// rather than a run-time one. Its only input is std: the rows are the ones
// std's bindings use, and the integer widths and Int ranges the
// internal/stdlibbindings package doc states, which the package's own
// tests generate.
//
// # Projection rows
//
// Each Nomi type crosses as these Go types, in both directions unless a row
// says otherwise:
//
//   - Int: rt.Int, an Int of any size, or a Go integer of a fixed width
//     (int8 to int64, uint16 to uint64, int, uint, uintptr). A parameter
//     takes a fixed width only when its declared range fits it (fits,
//     below); a result may be any width.
//   - Float: float64. Bool: bool. String: a Go string. Byte: a uint8.
//     Bytes: rt.Bytes or a byte slice.
//   - List<T>: a Go slice of T's Go type other than a byte, or *rt.List[T].
//   - Option<T>: rt.Option[T], or *T, where nil is None.
//   - Result<T, E>: rt.Result[T, E]. A Go function whose last result is an
//     error answers `Result<_, String>`, the error's text as the Err.
//   - Map<String, V>: rt.Map[string, V].
//   - A tuple: several Go results, or a Go struct of one exported field per
//     component, in order; an anonymous one names them F0, F1, ...
//     (tupleStruct).
//   - Unit: rt.Unit. As a result, any Go value: the Nomi side drops it.
//   - A struct: a Go struct of exported fields, each named the snake_case
//     of its Go name, exactly the declared fields. A Nomi field whose name
//     ends in `?` is the Go field named without it: Go's Italic is
//     `italic?` (fieldKey).
//   - An enum: its tagged-struct encoding, a Go struct whose first field is
//     the tag, a uint8 kind, then the payloads' fields: rt's for std's
//     enums rt holds, and an adapter package's own, as internal/stdcanvas's
//     Step is std::picture's `Step` (taggedLayout, rtshapes.go). A
//     variant's fields are read as a struct's, by offset and unboxed.
//   - A distinct type over a scalar: the scalar's Go type. Duration is
//     rt.Duration and Instant rt.Instant, 64 bits of nanoseconds,
//     saturated and clamped on the way in (hostadapt.DurationNanos,
//     hostadapt.InstantNanosClamped).
//   - A `host type`: the Go type its row registers, as a handle, or for an
//     rt-held type (rtHeld) the rt value itself.
//   - A function: a Go func that takes *rt.Frame first and answers one value
//     that is not an error (callback).
//   - A type parameter of the declaration: rt.Value, the machine's own
//     value, untouched ("Type parameters" below).
//
// A Go function whose first parameter is *rt.Frame is handed the caller's
// frame. A Go function answers at least one value.
//
// An Int position carries the range its declared type admits (IntRange),
// read off a subtype chain's `when` bounds and an intersection's members.
// A Nomi-to-Go Int position takes a fixed-width Go integer only when that
// range fits it (fits): std's `Instant.as_nanos` is an `Int64` and fills
// an int64; a plain `Int` does not, and its Go function takes rt.Int.
// Generation refuses a row that breaks the rule and names the type to
// declare. The adapter still narrows with a checked conversion, which a
// value the declared range admits always passes.
//
// # Type parameters
//
// A generic `host fn` crosses each value of a type parameter as rt.Value,
// the value as the machine holds it, with no conversion either way
// (SParam). A type parameter of the generic `host type` whose body
// declares the function (`M` in std/actors/host's `Inbox<M>`) is one of
// the function's own (HostFunc.ReceiverParams). The Go function never reads it: it moves it, as
// std/testing's `last_or` takes a `List<T>` as *rt.List[rt.Value] and
// answers one of its items. A type parameter may be a parameter or the
// result, a List's element, and a callback's argument or result. It may not be a part of a tuple,
// a struct, an Option, a Result or an enum the adapter builds: a record's
// layout is chosen per instance, a T at Int a word slot and at String a
// reference, so an adapter built once cannot lay it out, and generation
// refuses it by name (paramInRecord). A Go function answers such a pair
// through a callback instead, whose argument the Nomi side builds at the
// instance's layout. Reading a record the Nomi side built is unchanged,
// since hostadapt reads a field of another layout by position, boxed. The
// builder lowers a call at the signature the checker instantiated it at
// (internal/irbuild's stdGenericHostSig), so one adapter serves every
// instance.
//
// # Register forms
//
// Each binding of at most hostadapt.MaxSlots operands is generated as its
// register form alone (regAdapter): the Go call over a hostadapt.Slots, an
// engine's registers as they are. A scalar operand is read unboxed and
// narrowed to its Go type, an Int into an rt.Int without a box; any other
// goes through the conversion an adapter over boxed values uses. The answer
// is written by the same rule, a tuple's components and an Option's or a
// Result's payload each into a slot; an answer of more than MaxSlots parts
// is refused. The form is a row of the file's regRows, which Bind hands to
// hostadapt.BindRows: it goes to Env.AddRegs with its operands' and its
// answer's slot types, and its adapter in Bind's table is the form over
// boxed values (hostadapt.Regs.Func), so a binding's conversions are
// written once. The boxed adapter is still built first, and dropped, so a
// binding is refused for what either form refuses. A binding of more
// operands keeps a boxed adapter of its own.
package hostgen
