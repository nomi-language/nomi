//! The syntax tree.
//!
//! A node is a [`Syntax`]: a [`Head`] every kind of node shares and the kind
//! with its own fields. The head holds the node's id, position, span and
//! comments, so a formatter reads comments and a checker keys what it
//! records the same way for every node.
//!
//! Declarations, statements, expressions and patterns are one type,
//! [`Node`], because the grammar puts one where another is expected: an
//! arm's body is a statement or an expression, a pattern holds literals, and
//! a block is an expression. A place that holds one kind only has that type,
//! such as `Syntax<Block>`. A type annotation is a [`TypeExpr`].
//!
//! The tree owns its text and holds no reference to the source.
//!
//! The declarations below state each field once, in source order, and
//! generate the walk over it ([`crate::shape`]).

use nomi_num::Int;

use crate::shape::{Field, Shape, View};
use crate::token::{DollarRef, Pos};

pub type Text = Box<str>;

/// A node's number, unique in its tree, which a stage after the parser keys
/// what it learns about the node by. Two nodes have one id when they are one
/// piece of source that the tree holds twice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u32);

/// The source text from `start` up to `end`, the position one past its last
/// byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: Pos,
    pub end: Pos,
}

impl Span {
    pub fn is_known(self) -> bool {
        self != Span::default()
    }
}

/// What every node has.
#[derive(Clone, Debug, Default)]
pub struct Head {
    pub id: NodeId,
    /// Where a message about the node points: its first token, or its
    /// operator. Unknown for a node the parser adds around another.
    pub pos: Pos,
    /// The tokens the node was read from, when the parser recorded them.
    pub span: Span,
    comments: Option<Box<Comments>>,
}

static NO_COMMENTS: Comments = Comments {
    leading: Vec::new(),
    trailing: Vec::new(),
    dangling_before: Vec::new(),
    dangling_after: Vec::new(),
    item: ItemComments {
        before: Vec::new(),
        trailing: Vec::new(),
        after: Vec::new(),
        parens: Vec::new(),
    },
};

impl Head {
    pub fn new(id: NodeId, pos: Pos) -> Head {
        Head {
            id,
            pos,
            ..Head::default()
        }
    }

    pub fn comments(&self) -> &Comments {
        self.comments.as_deref().unwrap_or(&NO_COMMENTS)
    }

    pub fn comments_mut(&mut self) -> &mut Comments {
        self.comments.get_or_insert_default()
    }
}

/// The comments attached to a node.
#[derive(Clone, Debug, Default)]
pub struct Comments {
    /// The comments and blank lines above a statement.
    pub leading: Vec<Trivia>,
    /// The comment after a statement, on its last line. On a block, the
    /// comments and blank lines after its last statement.
    pub trailing: Vec<Trivia>,
    /// Comments written where the grammar has no place for one, before the
    /// node.
    pub dangling_before: Vec<Trivia>,
    /// The same, after the node.
    pub dangling_after: Vec<Trivia>,
    /// The comments around the node as an item of a list.
    pub item: ItemComments,
}

/// The comments around an item of a list, such as an argument.
#[derive(Clone, Debug, Default)]
pub struct ItemComments {
    pub before: Vec<Trivia>,
    /// The comment after the item, on its line.
    pub trailing: Vec<Trivia>,
    pub after: Vec<Trivia>,
    /// The comments inside the parentheses around a single pattern.
    pub parens: Vec<Trivia>,
}

/// A comment, or one or more blank lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trivia {
    pub kind: TriviaKind,
    /// The comment with its `//`, or "" for blank lines.
    pub text: Text,
    pub pos: Pos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriviaKind {
    Comment = 0,
    BlankLine = 1,
}

/// A node of kind `K`.
#[derive(Clone, Debug)]
pub struct Syntax<K> {
    pub head: Head,
    pub kind: K,
}

pub type Node = Syntax<NodeKind>;
pub type TypeExpr = Syntax<TypeKind>;

impl<K> Syntax<K> {
    pub fn pos(&self) -> Pos {
        self.head.pos
    }

    /// This node of one kind as a [`Node`] or a [`TypeExpr`].
    pub fn up<T: From<K>>(self) -> Syntax<T> {
        Syntax {
            head: self.head,
            kind: self.kind.into(),
        }
    }
}

impl<K: Shape> Field for Syntax<K> {
    fn view(&self) -> View<'_> {
        View::Node(&self.head, self.kind.inner())
    }
    fn nodes_mut(&mut self, visit: &mut dyn FnMut(&mut Head, &mut dyn Shape)) {
        visit(&mut self.head, self.kind.inner_mut());
    }
}

impl<K: Shape> Field for Box<Syntax<K>> {
    fn view(&self) -> View<'_> {
        (**self).view()
    }
    fn nodes_mut(&mut self, visit: &mut dyn FnMut(&mut Head, &mut dyn Shape)) {
        (**self).nodes_mut(visit);
    }
}

/// Who sees a declaration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    /// Every file of the declaring module: the default.
    #[default]
    Internal = 0,
    /// Every file of every module, written `pub`.
    Public = 1,
    /// The declaring file alone, written `private`.
    Private = 2,
}

impl Field for Visibility {
    fn view(&self) -> View<'_> {
        View::Count(*self as i64)
    }
}

/// What a variant of an enum holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VariantKind {
    /// `Name`
    Bare,
    /// `Name(Type)`
    Positional,
    /// `Name{field: Type}`
    Struct,
    /// `Type`, whose variants join the enum's.
    Embedded,
}

impl Field for VariantKind {
    fn view(&self) -> View<'_> {
        View::Text(match self {
            VariantKind::Bare => "bare",
            VariantKind::Positional => "positional",
            VariantKind::Struct => "struct",
            VariantKind::Embedded => "embedded",
        })
    }
}

/// An operator as it is written, which [`crate::precedence`] knows it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Op(pub &'static str);

impl Field for Op {
    fn view(&self) -> View<'_> {
        View::Text(self.0)
    }
}

/// Declares structs with public fields, each a [`Shape`].
macro_rules! shapes {
    ($is_node:literal; $(
        $(#[$meta:meta])*
        $name:ident { $( $(#[$fmeta:meta])* $field:ident: $ty:ty, )* }
    )*) => {
        $(
            $(#[$meta])*
            #[derive(Clone, Debug)]
            pub struct $name { $( $(#[$fmeta])* pub $field: $ty, )* }

            impl Shape for $name {
                fn name(&self) -> &'static str {
                    stringify!($name)
                }
                fn is_node(&self) -> bool {
                    $is_node
                }
                #[allow(unused_variables)]
                fn fields<'a>(&'a self, visit: &mut dyn FnMut(&'static str, View<'a>)) {
                    $( visit(stringify!($field), Field::view(&self.$field)); )*
                }
                #[allow(unused_variables)]
                fn nodes_mut(&mut self, visit: &mut dyn FnMut(&mut Head, &mut dyn Shape)) {
                    $( Field::nodes_mut(&mut self.$field, visit); )*
                }
                fn inner(&self) -> &dyn Shape {
                    self
                }
                fn inner_mut(&mut self) -> &mut dyn Shape {
                    self
                }
            }
        )*
    };
}

/// Declares the records nodes hold, and lists them.
macro_rules! records {
    ($(
        $(#[$meta:meta])*
        $name:ident { $( $(#[$fmeta:meta])* $field:ident: $ty:ty, )* }
    )*) => {
        shapes! { false; $( $(#[$meta])* $name { $( $(#[$fmeta])* $field: $ty, )* } )* }

        $(impl Field for $name {
            fn view(&self) -> View<'_> {
                View::Record(self)
            }
            fn nodes_mut(&mut self, visit: &mut dyn FnMut(&mut Head, &mut dyn Shape)) {
                Shape::nodes_mut(self, visit);
            }
        })*

        const RECORDS: &[ShapeFields] = &[ $( (stringify!($name), &[$( stringify!($field) ),*]) ),* ];
    };
}

/// Declares node types and the enum over them. `boxed` before a type keeps
/// a rare large one out of line, so that it does not size every node.
macro_rules! nodes {
    ($(#[$enum_meta:meta])* $kinds:ident, $list:ident; $(
        $(#[$meta:meta])*
        $([$boxed:ident])? $name:ident { $( $(#[$fmeta:meta])* $field:ident: $ty:ty, )* }
    )*) => {
        shapes! { true; $( $(#[$meta])* $name { $( $(#[$fmeta])* $field: $ty, )* } )* }

        $(#[$enum_meta])*
        #[derive(Clone, Debug)]
        pub enum $kinds { $( $name(payload!($name $($boxed)?)), )* }

        $(impl From<$name> for $kinds {
            fn from(x: $name) -> $kinds {
                $kinds::$name(x.into())
            }
        })*

        impl Shape for $kinds {
            fn name(&self) -> &'static str {
                self.inner().name()
            }
            fn is_node(&self) -> bool {
                true
            }
            fn fields<'a>(&'a self, visit: &mut dyn FnMut(&'static str, View<'a>)) {
                self.inner().fields(visit);
            }
            fn nodes_mut(&mut self, visit: &mut dyn FnMut(&mut Head, &mut dyn Shape)) {
                self.inner_mut().nodes_mut(visit);
            }
            fn inner(&self) -> &dyn Shape {
                match self { $( $kinds::$name(x) => x.inner(), )* }
            }
            fn inner_mut(&mut self) -> &mut dyn Shape {
                match self { $( $kinds::$name(x) => x.inner_mut(), )* }
            }
        }

        const $list: &[ShapeFields] = &[ $( (stringify!($name), &[$( stringify!($field) ),*]) ),* ];
    };
}

macro_rules! payload {
    ($name:ident) => { $name };
    ($name:ident boxed) => { Box<$name> };
}

type ShapeFields = (&'static str, &'static [&'static str]);

/// Every type of the tree with its fields' names, for the test that holds
/// them to the Go compiler's.
pub fn declared() -> impl Iterator<Item = &'static ShapeFields> {
    RECORDS.iter().chain(TYPES).chain(NODES)
}

type NodeBox = Box<Node>;
type TypeBox = Box<TypeExpr>;

// The comments around a record that is an item of a list are in its
// `comments` field, where a node's are in its head.
records! {
    PathSegment { name: Text, pos: Pos, }
    TypeParam {
        name: Text,
        bounds: Vec<TypeExpr>,
        default: Option<TypeBox>,
        comments: ItemComments,
        pos: Pos,
    }
    WhereConstraint { name: Text, bounds: Vec<TypeExpr>, pos: Pos, }
    /// A parameter of a function or a lambda.
    Param {
        /// "" when `destructure` takes the argument apart, or when only the
        /// type is written.
        name: Text,
        destructure: Option<NodeBox>,
        type_annotation: Option<TypeBox>,
        default: Option<NodeBox>,
        /// Whether only the type is written, as in an interface's method.
        type_only: bool,
        comments: ItemComments,
        pos: Pos,
    }
    StringText { value: Text, dollars: Vec<DollarRef>, }
    StringExpr { expr: NodeBox, }
    /// A `..head` among a literal's items, after `at` of them.
    Spread { head: NodeBox, at: u32, pos: Pos, }
    MapEntry { key: NodeBox, value: NodeBox, }
    StructFieldVal {
        /// "" for a positional value.
        name: Text,
        value: NodeBox,
        leading_comments: Vec<Trivia>,
        trailing: Vec<Trivia>,
        source: Text,
        pos: Pos,
    }
    StructPatternField {
        name: Text,
        name_pos: Pos,
        binding: Text,
        binding_pos: Pos,
        pattern: Option<NodeBox>,
        comments: ItemComments,
    }
    MapPatternEntry { key: NodeBox, pattern: NodeBox, }
    /// What stands between an attached test and the declaration it tests.
    AttachedTestAfter { is_doc: bool, doc: Text, trivia: Option<Trivia>, }
    EmbedPattern { text: Text, pos: Pos, width: u32, }

    StructField {
        name: Text,
        type_annotation: Option<TypeBox>,
        default: Option<NodeBox>,
        leading_comments: Vec<Trivia>,
        trailing: Vec<Trivia>,
        doc: Text,
    }
    EnumVariant {
        name: Text,
        kind: VariantKind,
        data_type_expr: Option<TypeBox>,
        fields: Vec<Syntax<StructField>>,
        embedded_type_expr: Option<TypeBox>,
        end_trivia: Vec<Trivia>,
        leading_comments: Vec<Trivia>,
        trailing: Vec<Trivia>,
        doc: Text,
    }
    /// An arm of a `case` or of a `let … else`.
    CaseBranch { pattern: NodeBox, guard: Option<NodeBox>, body: NodeBox, end: Pos, }
    InterfaceMethod {
        name: Text,
        type_params: Vec<TypeParam>,
        params: Vec<Param>,
        params_end_trivia: Vec<Trivia>,
        return_type_expr: Option<TypeBox>,
        body: Option<NodeBox>,
        open: bool,
        /// Whether the method is written `extern fn`.
        is_extern: bool,
        doc: Text,
        where_clauses: Vec<WhereConstraint>,
    }
    /// A `//!` test above a declaration.
    AttachedTest {
        body: Syntax<Block>,
        inline: bool,
        doc_after: Text,
        after: Vec<AttachedTestAfter>,
        trailing_prompt_blanks: u32,
        end: Pos,
    }
}

/// A part of an interpolated string.
#[derive(Clone, Debug)]
pub enum StringPart {
    Text(StringText),
    Expr(StringExpr),
}

impl Field for StringPart {
    fn view(&self) -> View<'_> {
        match self {
            StringPart::Text(x) => x.view(),
            StringPart::Expr(x) => x.view(),
        }
    }
    fn nodes_mut(&mut self, visit: &mut dyn FnMut(&mut Head, &mut dyn Shape)) {
        match self {
            StringPart::Text(_) => {}
            StringPart::Expr(x) => Field::nodes_mut(x, visit),
        }
    }
}

nodes! {
    /// The kinds of type annotation.
    TypeKind, TYPES;
    SimpleType { name: Text, }
    /// `db::posts.Post`: the node's position is the file path's.
    QualifiedType { module: Text, path: Vec<PathSegment>, member: TypeBox, }
    GenericType { name: Text, params: Vec<TypeExpr>, }
    FuncType {
        params: Vec<TypeExpr>,
        ret: Option<TypeBox>,
        end_trivia: Vec<Trivia>,
    }
    /// `A and B`
    ConjunctionType { members: Vec<TypeExpr>, }
    SelfType {}
    AnonStructType { fields: Vec<Syntax<StructField>>, end_trivia: Vec<Trivia>, }
    DotVariantType {
        name: Text,
        /// The enum the variant belongs to, when the parser can tell.
        resolved_enum: Text,
    }
}

nodes! {
    /// The kinds of declaration, statement, expression and pattern.
    NodeKind, NODES;

    // Expressions.

    IntLit { value: Int, lexeme: Text, }
    FloatLit { value: f64, lexeme: Text, }
    DecimalLit { lexeme: Text, }
    PercentLit { lexeme: Text, }
    CodepointLit { value: char, lexeme: Text, }
    [boxed] StringLit {
        value: Text,
        triple: bool,
        raw: bool,
        end: Pos,
        dollars: Vec<DollarRef>,
        /// The string as written, when that is not how `value` would be
        /// written again.
        source: Text,
    }
    StringInterp { parts: Vec<StringPart>, triple: bool, end: Pos, source: Text, }
    /// `` Html`…` ``
    TaggedString {
        tag: Text,
        raw: bool,
        triple: bool,
        parts: Vec<StringPart>,
        /// The column a multi-line string's lines start at once their common
        /// indentation is gone, or 0.
        body_col: u32,
    }
    [boxed] ListLit {
        type_name: Option<TypeBox>,
        items: Vec<Node>,
        spreads: Vec<Spread>,
        end_trivia: Vec<Trivia>,
    }
    [boxed] MapLit {
        type_name: Option<TypeBox>,
        entries: Vec<MapEntry>,
        spreads: Vec<Spread>,
        end_trivia: Vec<Trivia>,
    }
    TupleLit { items: Vec<Node>, }
    Ident { name: Text, }
    SelfExpr {}
    TypeIdent { name: Text, }
    Unary { op: Op, right: NodeBox, }
    Is { value: NodeBox, pattern: NodeBox, }
    /// `value as Type`
    Ascription { value: NodeBox, ty: TypeBox, }
    Binary { left: NodeBox, op: Op, right: NodeBox, }
    GroupedExpr { expr: NodeBox, }
    If {
        /// Absent in a pipe's stage, which tests the piped value.
        cond: Option<NodeBox>,
        /// The pattern of `if cond is pattern then`, in a pipe's stage.
        cond_pattern: Option<NodeBox>,
        then: Box<Syntax<Block>>,
        /// A [`Block`], or the [`If`] of an `else if`.
        otherwise: Option<NodeBox>,
        /// Whether this is a pipe's stage with a condition written after
        /// `if`, which the stage before it holds.
        stage_prefix: bool,
        inline: bool,
    }
    /// `with target = value`
    With { target: Box<Syntax<FieldAccess>>, value: NodeBox, }
    Defer { call: NodeBox, on_error: bool, on_pos: Pos, }
    /// `dbg expr`. Without an expression, the pipe stage `|> dbg`.
    Dbg { expr: Option<NodeBox>, }
    /// `must expr`
    Unwrap { expr: NodeBox, }
    Todo { reason: Option<Box<Syntax<StringLit>>>, }
    Unreachable { reason: Option<Box<Syntax<StringLit>>>, }
    ConcurrentBlock { scope: Option<Box<Syntax<Ident>>>, body: Box<Syntax<Block>>, }
    Block { stmts: Vec<Node>, end: Pos, }
    [boxed] Call {
        func: NodeBox,
        args: Vec<Node>,
        end_trivia: Vec<Trivia>,
        type_args: Vec<TypeExpr>,
    }
    /// `.Name`, whose enum the place it stands in gives.
    DotVariant {
        name: Text,
        /// The enum, when the parser can tell.
        resolved_enum: Text,
    }
    FilePath { segments: Vec<PathSegment>, }
    FieldAccess { object: NodeBox, field: Box<Syntax<Ident>>, }
    [boxed] StructLit {
        type_name: Option<TypeBox>,
        fields: Vec<StructFieldVal>,
        positional: Vec<StructFieldVal>,
        spread: Option<NodeBox>,
        spread_pos: Pos,
        end_trivia: Vec<Trivia>,
    }
    RangeLit { start: Option<NodeBox>, end: Option<NodeBox>, inclusive: bool, }
    Lambda { params: Vec<Param>, body: Box<Syntax<Block>>, end: Pos, arrow_pos: Pos, }
    Return { value: Option<NodeBox>, }
    Break { value: Option<NodeBox>, }
    Continue { value: Option<NodeBox>, }
    /// `try expr`. Without an expression, the pipe stage `|> try`.
    TryOp { expr: Option<NodeBox>, }
    /// The pipe stage `|> then x -> …`.
    Then { lambda: Box<Syntax<Lambda>>, }
    /// The pipe stage `|> tap x -> …` or `|> tap f`.
    Tap { lambda: Option<Box<Syntax<Lambda>>>, name: Option<NodeBox>, }
    /// `old` in an update: the field's value before it.
    CurrentValue {}
    NamedArg { name: Text, value: NodeBox, }
    Case {
        /// Absent in a pipe's stage, and in a `case` whose arms are
        /// conditions.
        value: Option<NodeBox>,
        branches: Vec<Syntax<CaseBranch>>,
        stage_prefix: bool,
    }

    // Statements.

    Binding { name: Text, type_annotation: Option<TypeBox>, value: NodeBox, }
    PatternDestructure { pattern: NodeBox, value: NodeBox, assert_pos: Pos, }
    PatternBinding {
        pattern: NodeBox,
        value: NodeBox,
        otherwise: Option<Box<Syntax<BindingElse>>>,
    }
    /// The `else` of a pattern binding: a body, or arms over what did not
    /// match.
    BindingElse {
        block: Option<Box<Syntax<Block>>>,
        arms: Vec<Syntax<CaseBranch>>,
        end: Pos,
    }
    ExprStmt { expr: NodeBox, }
    /// Source the parser passed over, in a tree read past its errors.
    ErrorNode { message: Text, end: Pos, }
    /// `assert expr` or `refute expr`. Without an expression, the pipe stage.
    Assertion { refute: bool, expr: Option<NodeBox>, }
    [boxed] Subtests {
        rows: Option<NodeBox>,
        pattern: Option<NodeBox>,
        name: Option<NodeBox>,
        body: Box<Syntax<Block>>,
        piped: bool,
        stage_leading: Vec<Trivia>,
    }

    // Patterns.

    WildcardPattern {}
    IdentPattern { name: Text, }
    AsPattern { pattern: NodeBox, name: Text, name_pos: Pos, }
    OrPattern { alternatives: Vec<Node>, }
    EnumPattern {
        variant: TypeBox,
        binding: Text,
        binding_col: u32,
        payload: Option<NodeBox>,
    }
    [boxed] StructPattern {
        type_name: Option<TypeBox>,
        fields: Vec<StructPatternField>,
        rest: bool,
        rest_pos: Pos,
        rest_comments: ItemComments,
    }
    TuplePattern { patterns: Vec<Node>, flat: bool, }
    [boxed] ListPattern {
        type_name: Option<TypeBox>,
        heads: Vec<Node>,
        tail_spread: Option<NodeBox>,
        tails: Vec<Node>,
        bare_rest: bool,
        spread_pos: Pos,
        end_trivia: Vec<Trivia>,
    }
    [boxed] MapPattern {
        type_name: Option<TypeBox>,
        entries: Vec<MapPatternEntry>,
        end_trivia: Vec<Trivia>,
    }

    // Declarations.

    [boxed] TestDecl {
        name: Text,
        group: bool,
        subtests: Option<Box<Syntax<GroupSubtests>>>,
        clock: Option<NodeBox>,
        clock_pos: Pos,
        clock_leading: Vec<Trivia>,
        clock_trailing: Vec<Trivia>,
        boot: Option<NodeBox>,
        setup: Option<NodeBox>,
        context_pattern: Option<NodeBox>,
        body: Option<Box<Syntax<Block>>>,
        name_pos: Pos,
        boot_pos: Pos,
        setup_pos: Pos,
    }
    [boxed] GroupSubtests {
        rows: NodeBox,
        pattern: Option<NodeBox>,
        name: Option<NodeBox>,
        end_trivia: Vec<Trivia>,
        end: Pos,
    }
    [boxed] StructDef {
        attached_tests: Vec<Syntax<AttachedTest>>,
        name: Text,
        visibility: Visibility,
        opaque: bool,
        type_params: Vec<TypeParam>,
        where_clauses: Vec<WhereConstraint>,
        fields: Vec<Syntax<StructField>>,
        end_trivia: Vec<Trivia>,
        rule: Option<NodeBox>,
        rule_pos: Pos,
        rule_leading: Vec<Trivia>,
        rule_trailing: Vec<Trivia>,
        items: Vec<Node>,
        doc: Text,
    }
    [boxed] EnumDef {
        attached_tests: Vec<Syntax<AttachedTest>>,
        name: Text,
        visibility: Visibility,
        opaque: bool,
        type_params: Vec<TypeParam>,
        where_clauses: Vec<WhereConstraint>,
        variants: Vec<Syntax<EnumVariant>>,
        items: Vec<Node>,
        end_trivia: Vec<Trivia>,
        doc: Text,
    }
    [boxed] TypeDef {
        attached_tests: Vec<Syntax<AttachedTest>>,
        name: Text,
        visibility: Visibility,
        opaque: bool,
        type_params: Vec<TypeParam>,
        inner_type_expr: Option<TypeBox>,
        subtype: bool,
        more_parents: Vec<TypeExpr>,
        where_clauses: Vec<WhereConstraint>,
        rule: Option<NodeBox>,
        rule_pos: Pos,
        rule_leading: Vec<Trivia>,
        rule_trailing: Vec<Trivia>,
        items: Vec<Node>,
        end_trivia: Vec<Trivia>,
        doc: Text,
    }
    [boxed] TypeAlias {
        attached_tests: Vec<Syntax<AttachedTest>>,
        name: Text,
        visibility: Visibility,
        target_type_expr: Option<TypeBox>,
        bounds: Vec<TypeExpr>,
        type_params: Vec<TypeParam>,
        where_clauses: Vec<WhereConstraint>,
        doc: Text,
    }
    [boxed] InterfaceDef {
        attached_tests: Vec<Syntax<AttachedTest>>,
        name: Text,
        visibility: Visibility,
        type_params: Vec<TypeParam>,
        where_clauses: Vec<WhereConstraint>,
        methods: Vec<Syntax<InterfaceMethod>>,
        end_trivia: Vec<Trivia>,
        doc: Text,
        end: Pos,
    }
    [boxed] ImplBlock {
        attached_tests: Vec<Syntax<AttachedTest>>,
        interface: Option<TypeBox>,
        receiver: Option<TypeBox>,
        generics: Vec<TypeParam>,
        where_clauses: Vec<WhereConstraint>,
        items: Vec<Node>,
        end_trivia: Vec<Trivia>,
        doc: Text,
        end: Pos,
    }
    /// `derive A and B`
    [boxed] ImplConformance {
        attached_tests: Vec<Syntax<AttachedTest>>,
        /// The first of `interfaces`, with its id.
        interface: Option<TypeBox>,
        interfaces: Vec<TypeExpr>,
        receiver: Option<TypeBox>,
        options: Option<NodeBox>,
        generics: Vec<TypeParam>,
        where_clauses: Vec<WhereConstraint>,
        derive: bool,
        doc: Text,
    }
    [boxed] ImportStmt {
        module_path: Vec<Node>,
        /// How many of `module_path`'s segments name the file.
        file_segments: u32,
        names: Vec<Node>,
        /// One for each of `names`.
        aliases: Vec<Option<Node>>,
        module_alias: Option<NodeBox>,
        public: bool,
        braced: bool,
        include_parent: bool,
        self_pos: Pos,
        /// The paths below this import that the file writes, sorted.
        path_uses: Vec<Text>,
    }
    ImportBlock { entries: Vec<Syntax<ImportStmt>>, public: bool, end_trivia: Vec<Trivia>, }
    [boxed] OnceBinding {
        attached_tests: Vec<Syntax<AttachedTest>>,
        name: Text,
        visibility: Visibility,
        type_annotation: Option<TypeBox>,
        value: NodeBox,
        doc: Text,
    }
    /// A declaration a word that is no keyword opens, as in ``phrase greeting
    /// `…` ``.
    [boxed] KeywordDecl {
        keyword: Text,
        name: Text,
        visibility: Visibility,
        has_params: bool,
        params: Vec<Param>,
        params_end_trivia: Vec<Trivia>,
        return_type_expr: Option<TypeBox>,
        body: Option<Box<Syntax<StringLit>>>,
        body_tag: Text,
        body_col: u32,
        doc: Text,
        name_pos: Pos,
    }
    [boxed] EmbedDecl {
        name: Text,
        visibility: Visibility,
        body: Option<Box<Syntax<StringLit>>>,
        body_col: u32,
        patterns: Vec<EmbedPattern>,
        doc: Text,
        name_pos: Pos,
    }
    [boxed] FuncDef {
        attached_tests: Vec<Syntax<AttachedTest>>,
        name: Text,
        visibility: Visibility,
        export: bool,
        export_pos: Pos,
        type_params: Vec<TypeParam>,
        params: Vec<Param>,
        params_end_trivia: Vec<Trivia>,
        return_type_expr: Option<TypeBox>,
        where_clauses: Vec<WhereConstraint>,
        body: Option<Box<Syntax<Block>>>,
        doc: Text,
        fn_col: u32,
    }
    [boxed] ExternFunc {
        name: Text,
        visibility: Visibility,
        attached_tests: Vec<Syntax<AttachedTest>>,
        type_params: Vec<TypeParam>,
        params: Vec<Param>,
        params_end_trivia: Vec<Trivia>,
        return_type_expr: Option<TypeBox>,
        where_clauses: Vec<WhereConstraint>,
        doc: Text,
    }
    [boxed] ExternType {
        name: Text,
        visibility: Visibility,
        type_params: Vec<TypeParam>,
        where_clauses: Vec<WhereConstraint>,
        attached_tests: Vec<Syntax<AttachedTest>>,
        items: Vec<Node>,
        end_trivia: Vec<Trivia>,
        doc: Text,
    }
}
