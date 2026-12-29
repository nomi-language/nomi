//! The declarations of std the language itself names.
//!
//! A rule that is about `Int`, `Option` or `Iter` asks for the declaration
//! here, by a constant. Nothing recognizes one by its name's text.

use crate::arena::DeclId;
use crate::table::HashMap;

macro_rules! known_items {
    ($($name:ident $module:literal $text:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Item { $($name,)* }

        /// Every item, with its module and its name there.
        pub const ITEMS: &[(Item, &str, &str)] = &[$((Item::$name, $module, $text),)*];
    };
}

known_items! {
    Int "std/int" "Int",
    Float "std/float" "Float",
    Decimal "std/decimal" "Decimal",
    String "std/strings" "String",
    Byte "std/bytes" "Byte",
    Bytes "std/bytes" "Bytes",
    Unit "std/unit" "Unit",
    Infallible "std/results" "Infallible",
    Bool "std/bool" "Bool",
    True "std/bool" "True",
    False "std/bool" "False",
    List "std/lists" "List",
    Map "std/maps" "Map",
    Set "std/sets" "Set",
    Vector "std/vectors" "Vector",
    Option "std/option" "Option",
    Result "std/results" "Result",
    Ordering "std/comparable" "Ordering",
    Json "std/json" "Json",
    JsonShapeError "std/json" "Json.ShapeError",
    Iter "std/iter" "Iter",
    Equatable "std/equatable" "Equatable",
    Hashable "std/hashable" "Hashable",
    Comparable "std/comparable" "Comparable",
    Debug "std/debug" "Debug",
    Display "std/display" "Display",
    ToJson "std/json" "ToJson",
    FromJson "std/json" "FromJson",
    JsonCase "std/json" "Json.Case",
    Parse "std/parse" "Parse",
    ParseFields "std/parse" "ParseFields",
    Variants "std/variants" "Variants",
    Struct "std/structs" "Struct",
    DistinctInterface "std/structs" "Distinct",
    OptionFrom "std/convert" "OptionFrom",
    Add "std/add" "Add",
    Subtract "std/subtract" "Subtract",
    Multiply "std/multiply" "Multiply",
    Divide "std/divide" "Divide",
    Remainder "std/remainder" "Remainder",
    BitwiseAnd "std/bitwise" "BitwiseAnd",
    BitwiseOr "std/bitwise" "BitwiseOr",
    BitwiseXor "std/bitwise" "BitwiseXor",
    BitwiseNot "std/bitwise" "BitwiseNot",
    ShiftLeft "std/bitwise" "ShiftLeft",
    ShiftRight "std/bitwise" "ShiftRight",
    Contains "std/contains" "Contains",
    Range "std/ranges" "Range",
    Codepoint "std/code_points" "Codepoint",
    From "std/convert" "From",
    Literal "std/literals" "Literal",
    CheckedLiteral "std/literals" "CheckedLiteral",
    Fragment "std/literals" "Fragment",
    LiteralError "std/literals" "LiteralError",
    Html "std/html" "Html",
    ToHtml "std/html" "ToHtml",
    Regex "std/regex" "Regex",
    Type "std/type" "Type",
    Route "std/http" "Route",
    Assertable "std/assertions" "Assertable",
    AssertionFailure "std/assertions" "AssertionFailure",
    Clock "std/testing" "Clock",
    Startup "std/startup" "Startup",
    Files "std/embed" "Files",
    Phrase "std/phrase" "Phrase",
    Noun "std/phrase" "Noun",
    Localize "std/localize" "Localize",
    Date "std/calendar" "Date",
    Time "std/calendar" "Time",
    NaiveDateTime "std/calendar" "NaiveDateTime",
    DateTime "std/calendar" "DateTime",
    Instant "std/instant" "Instant",
    Uuid "std/uuid" "Uuid",
    Presence "std/presence" "Presence",
    Money "std/money" "Money",
    ConcurrentScope "std/concurrency" "ConcurrentScope",
    Task "std/tasks" "Task",
    Actor "std/actors" "Actor",
    Emitter "std/streams" "Emitter",
    Release "std/resources" "Release",
    Commit "std/resources" "Commit",
    Reader "std/io" "Reader",
    Writer "std/io" "Writer",
    Duration "std/duration" "Duration",
    NonZeroInt "std/int" "NonZeroInt",
    NonNegativeInt "std/int" "NonNegativeInt",
    PositiveInt "std/int" "PositiveInt",
    NonZeroFloat "std/float" "NonZeroFloat",
    NonNegativeFloat "std/float" "NonNegativeFloat",
    PositiveFloat "std/float" "PositiveFloat",
    NonZeroDecimal "std/decimal" "NonZeroDecimal",
    NonNegativeDecimal "std/decimal" "NonNegativeDecimal",
    PositiveDecimal "std/decimal" "PositiveDecimal",
    NonZeroDuration "std/duration" "NonZeroDuration",
    NonNegativeDuration "std/duration" "NonNegativeDuration",
    PositiveDuration "std/duration" "PositiveDuration",
    NonEmptyList "std/lists" "NonEmptyList",
    NonEmptyVector "std/vectors" "NonEmptyVector",
    NonEmptyMap "std/maps" "NonEmptyMap",
    NonEmptySet "std/sets" "NonEmptySet",
    NonEmptyString "std/strings" "NonEmptyString",
}

/// The declarations a program's std holds. One is absent when the program
/// was made without its module, as a small test's is.
#[derive(Clone, Default)]
pub struct Known {
    decls: HashMap<Item, DeclId>,
    items: HashMap<DeclId, Item>,
}

impl Known {
    pub(crate) fn insert(&mut self, item: Item, decl: DeclId) {
        self.decls.insert(item, decl);
        self.items.insert(decl, item);
    }

    pub fn get(&self, item: Item) -> Option<DeclId> {
        self.decls.get(&item).copied()
    }

    /// The item `decl` is.
    pub fn item(&self, decl: DeclId) -> Option<Item> {
        self.items.get(&decl).copied()
    }

    pub fn is(&self, decl: DeclId, item: Item) -> bool {
        self.item(decl) == Some(item)
    }
}
