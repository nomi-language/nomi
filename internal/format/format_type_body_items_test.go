package format

import "testing"

// A struct's body holds its fields, a blank line, its rule, a blank line,
// then its functions and once bindings, a blank line between each.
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

// A struct's rule written tight against its fields gains the blank line
// above it.
func TestFormat_StructRuleGainsABlankLine(t *testing.T) {
	migrates(t, `struct Span
    lo: Int
    hi: Int
    when fn s -> s.lo <= s.hi
end
`, `struct Span
    lo: Int
    hi: Int

    when fn s -> s.lo <= s.hi
end
`)
}

// A `type`'s or `subtype`'s rule is its body's first line, with no blank
// line above it, and a blank line separates it from the first item.
func TestFormat_TypeBodyRuleThenItems(t *testing.T) {
	migrates(t, `subtype Port Int

    when fn p -> p >= 1 // a port
    once http: Port = 80
    fn next(p: Port) -> Int
        p + 1
    end
end
`, `subtype Port Int
    when fn p -> p >= 1 // a port

    once http: Port = 80

    fn next(p: Port) -> Int
        p + 1
    end
end
`)
}

// A body of items alone starts on the line below the header.
func TestFormat_TypeAndHostTypeBodiesOfItems(t *testing.T) {
	roundTrip(t, `type Meters Int
    fn double(m: Meters) -> Meters
        Meters(v) = m
        Meters(v * 2)
    end
end

pub host type Bytes
    pub host fn size(b: Bytes) -> Int
    pub host fn get(b: Bytes, i: Int) -> Int
end
`)
}

// An empty body is one line, `end` on the header's line.
func TestFormat_EmptyTypeBodiesAreOneLine(t *testing.T) {
	migrates(t, `pub type Days Int
end

pub type Expired
end

pub host type Float
end

subtype Small Int and Positive
end
`, `pub type Days Int end

pub type Expired end

pub host type Float end

subtype Small Int and Positive end
`)
}
