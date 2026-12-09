package analysis

import "testing"

// `embeds T` makes T a subtype of the enum: T values flow into
// enum-typed positions without explicit qualified construction.

func TestEmbed_SubtypeCoercion_DistinctType_Assignment(t *testing.T) {
	src := `type UserId String end
enum Identifier
    embeds UserId
    Anonymous
end
fn demo() -> Identifier
  uid: UserId = UserId("alice")
  uid
end`
	_, errs := checkSource(src)
	expectNoErrors(t, errs)
}

func TestEmbed_SubtypeCoercion_DistinctType_FunctionArg(t *testing.T) {
	src := `type UserId String end
enum Identifier
    embeds UserId
    Anonymous
end
fn render(_id: Identifier) -> String
    "x"
end
fn demo() -> String
  uid: UserId = UserId("alice")
  render(uid)
end`
	_, errs := checkSource(src)
	expectNoErrors(t, errs)
}

func TestEmbed_SubtypeCoercion_DistinctType_ListElement(t *testing.T) {
	src := `type UserId String end
enum Identifier
    embeds UserId
    Anonymous
end
fn demo() -> List<Identifier>
  uid: UserId = UserId("alice")
  [uid, UserId("bob"), Identifier.Anonymous]
end`
	_, errs := checkSource(src)
	expectNoErrors(t, errs)
}

func TestEmbed_SubtypeCoercion_StructEmbed_Assignment(t *testing.T) {
	src := `struct Circle
    radius: Float
end
enum Shape
    embeds Circle
    Point
end
fn demo() -> Shape
  c: Circle = Circle{radius: 5.0}
  c
end`
	_, errs := checkSource(src)
	expectNoErrors(t, errs)
}

func TestEmbed_SubtypeCoercion_StructEmbed_ListElement(t *testing.T) {
	src := `struct Circle
    radius: Float
end
struct Rectangle
    width: Float
    height: Float
end
enum Shape
    embeds Circle
    embeds Rectangle
    Point
end
fn demo() -> List<Shape>
  c: Circle = Circle{radius: 5.0}
  [c, Rectangle{width: 3.0, height: 4.0}, Shape.Point]
end`
	_, errs := checkSource(src)
	expectNoErrors(t, errs)
}

// Wrapping-distinct embed payload is the inner type, not the wrapped
// distinct. Pattern destructure binds the inner type directly. This
// matches how a standalone distinct destructure works (`case uid {
// UserId(name) -> name }` where name: String) — embed shouldn't add
// a layer of nesting just because the type now lives inside a variant.
func TestEmbed_WrappingDistinct_PatternBindsInner(t *testing.T) {
	src := `type UserId String end
enum Identifier
    embeds UserId
    Anonymous
end
fn label(id: Identifier) -> String
  case id
    Identifier.UserId(name) -> name
    Identifier.Anonymous -> "anonymous"
  end
end`
	_, errs := checkSource(src)
	expectNoErrors(t, errs)
}

// Wrapping-distinct embed: qualified construction takes the inner
// type directly. `Identifier.UserId("alice")` is one-step; the
// previous `Identifier.UserId(UserId("alice"))` two-step form is
// no longer valid (it would pass UserId where String is expected).
func TestEmbed_WrappingDistinct_QualifiedConstructionTakesInner(t *testing.T) {
	src := `type UserId String end
enum Identifier
    embeds UserId
    Anonymous
end
fn make() -> Identifier
  Identifier.UserId("alice")
end`
	_, errs := checkSource(src)
	expectNoErrors(t, errs)
}

// Subtype coercion still works: a bare UserId value flows into an
// Identifier-typed slot. The variant payload change doesn't affect
// the subtype rule because subtyping operates on the wrapping type
// (UserId ≤ Identifier), not on the variant's payload type.
func TestEmbed_WrappingDistinct_SubtypeCoercionStillWorks(t *testing.T) {
	src := `type UserId String end
enum Identifier
    embeds UserId
    Anonymous
end
fn make() -> Identifier
  uid: UserId = UserId("alice")
  uid
end`
	_, errs := checkSource(src)
	expectNoErrors(t, errs)
}

// `embeds Iface` is not allowed — interfaces aren't structs or distincts,
// so there's no meaningful subtyping to install (that would be open
// polymorphism, which spec §4 *Embedded Types* does not allow). Without this
// check the declaration silently no-ops: parses fine, but no constructor is created
// and no widening occurs. Diagnostic must point the reader at the
// single-payload variant form, which is the right shape for an
// interface-typed payload.
func TestEmbed_InterfaceTypeRejected(t *testing.T) {
	src := `interface Renderable
    fn render(value: self) -> String
end
enum Wrapper
    embeds Renderable
    Empty
end`
	_, errs := checkSource(src)
	expectError(t, errs, "embeds requires a struct or distinct type, got interface Renderable")
}
