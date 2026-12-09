package format

import "testing"

// A struct's body keeps its fields and rule as written, then a blank line,
// then its functions and once bindings, a blank line between each, as in
// an `impl Type` block.
func TestFormat_StructBodyItemsRoundTrip(t *testing.T) {
	roundTrip(t, `pub struct Box<T>
    value: T
    count: Int
    when count >= 0

    /// The box's value.
    pub fn get(b: Box<T>) -> T
        b.value
    end

    private fn helper(b: Box<T>) -> Int
        b.count
    end

    pub once empty: Int = 0

    host fn native(n: Int) -> Int
end
`)
}

// An enum's body keeps its variants, then its items.
func TestFormat_EnumBodyItemsRoundTrip(t *testing.T) {
	roundTrip(t, `enum Shape
    Dot
    Ring Int

    once unit: Shape = Shape.Dot

    fn size(s: Shape) -> Int
        case s
            .Dot     -> 0
            .Ring(n) -> n
        end
    end
end
`)
}

// Items written tight against the fields and each other gain the blank
// lines an impl block's items have: one after the fields and one around
// each function with a body, none between one-line host functions.
func TestFormat_TypeBodyItemsGainBlankLines(t *testing.T) {
	migrates(t, `struct Box
    value: Int
    fn get(b: Box) -> Int
        b.value
    end
    host fn native(n: Int) -> Int
    host fn other(n: Int) -> Int
end
`, `struct Box
    value: Int

    fn get(b: Box) -> Int
        b.value
    end

    host fn native(n: Int) -> Int
    host fn other(n: Int) -> Int
end
`)
}

// A type with its functions in an `impl Type` block formats as it did:
// the formatter moves nothing into the body.
func TestFormat_ImplBlockFormStaysAsWritten(t *testing.T) {
	roundTrip(t, `struct Box
    value: Int
end

impl Box
    fn get(b: Box) -> Int
        b.value
    end
end
`)
}
