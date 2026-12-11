module.exports = grammar({
  name: 'nomi',

  extras: $ => [
    /\s/,
    $.attached_comment_test_line_prompt,
    $.doc_comment,
    $.line_comment,
  ],

  // External scanner. Pure grammar can't reliably enforce the
  // "interpolation requires `${`" constraint inside strings —
  // tree-sitter's LR parser performs error recovery that treats a
  // bare `{` mid-string as an interpolation start, which
  // diverges from the lexer's actual semantics (bare `{` is plain
  // text — see `lexer/lexer.go`). This scanner emits
  // `string_content` and `triple_string_content` tokens directly,
  // consuming everything up to the relevant boundary chars (`"`,
  // `\`, `${`) and giving the parser no opportunity to recover.
  //
  // Raw backtick forms disable interpolation parsing entirely. Their
  // bodies are emitted by `raw_string_content`, which stops only at
  // the closing backtick (no `${` boundary, no escape processing —
  // backslash is literal).
  externals: $ => [
    $.string_content,
    $.triple_string_content,
    $.raw_string_content,
    // The end of a statement, a `case` arm or a header line at a line break:
    // zero-width, at the start of the next line, and emitted only where one
    // can end. The Go lexer ends a statement at a line break after a token
    // that can end one unless the next line starts with `|>`, `)`, `]`,
    // `where` or a binary operator, and its parser steps over the break
    // before `else` and `end`. Without this token a complete statement
    // (`x = a`, `f`, `Foo`) would extend into the next line as `a - 1`, the
    // call `f (2)` or the typed list `Foo [1]`. After a header (`fn f()`,
    // `if c then`, `fn x ->`, `case x`, `struct P`) it is the line break
    // that ends the header, so the body follows on the lines below; where a
    // header could also go on with an expression on its line (`then`, `->`,
    // an `else`), the token decides the block form.
    $._statement_end,
    // Line-leading attached test prompts. The first prompt opens an attached
    // test node; following body-line prompts are named extras so prompted
    // attached tests keep normal Nomi parsing/highlighting after each `//!`.
    $.attached_comment_test_prompt_marker,
    $.attached_comment_test_line_prompt,
    $._attached_test_prompt_group_end,
    // Zero-width, before the operand of `dbg`, `return`, `break` and
    // `todo`, and before `unreachable`'s reason, when that operand starts on the keyword's line. The Go parser
    // ends the statement at a line break after the keyword, so `n |> dbg`
    // followed by a line `same = dbg n` is two statements, not `dbg same`.
    $._same_line,
    // The contextual keyword `subtests`: the word at the start of a
    // statement when an expression and a comma follow it, as the Go parser
    // reads it. Anywhere else it is an identifier.
    $._subtests_keyword,
    // The contextual keyword `group`: the word where a top-level item starts
    // when the group's name string follows it, as the Go parser reads it.
    // Anywhere else it is an identifier.
    $._group_keyword,
    // The contextual keyword `host`: the word that opens a host declaration
    // when `fn` or `type` follows it on its line, as the Go parser reads it.
    // Anywhere else it is an identifier, so a binding, parameter or field
    // named `host` reads as one in every position.
    $.host_keyword,
    // The contextual keyword `private`: the modifier before a declaration's
    // keyword, emitted when a word follows it on its line that is not an
    // operator, as the Go parser reads it (IsVisibilityModifier). Anywhere
    // else it is an identifier, so a binding, parameter or field named
    // `private` reads as one.
    $.private_keyword,
    // The contextual keyword `subtests` as a pipe stage, after the `|>` of a
    // pipeline that stands as a statement, when a pattern follows it on its
    // line after a space (`rows |> subtests (input, want)`), as the
    // Go parser reads it. `x |> subtests(y)` leaves it an identifier.
    $._subtests_stage_keyword,
    // The contextual keyword `todo` with its reason, emitted only when a
    // string follows it on its line (`todo "parse the header"`). A bare
    // `todo` is an identifier: the compiler reads it as the placeholder or,
    // in the scope of a binding named `todo`, as that binding, which only
    // resolution can tell apart.
    $._todo_keyword,
    // The contextual keyword `concurrent`: the word that opens a concurrent
    // block when it ends its line, as the Go parser reads it. Anywhere else
    // it is an identifier, so `(concurrent)`, which `nomi fmt` writes for
    // the name, reads the name.
    $._concurrent_keyword,
    // Zero-width, before an inline `if`'s `else` when it stands on the line
    // its branch ends on. The Go parser takes an `else` on a later line as
    // the `else` of the block `if` around it, so in
    // `if a then\n    if b then f()\nelse` the `else` is the outer `if`'s.
    $._same_line_else,
  ],

  word: $ => $._name,

  conflicts: $ => [
    // `if Some(c) == w then` and `if Some(c) = w then`: a capitalized name
    // before `(` is a call's function or an enum pattern's head until the
    // `==` or the `=` decides; where both read, the pattern wins
    // (enum_pattern's dynamic precedence). After `fn` the same name may
    // also be a declaration's or a lambda parameter's.
    [$._enum_pattern_head, $._callable_expression],
    [$.function_definition, $._enum_pattern_head],
    [$.function_definition, $._simple_type, $._enum_pattern_head, $._struct_name],
    // `{..m, ...}`: a brace whose first item is a spread is a struct update
    // or a map literal until its first entry, `name:` or `key =>`, decides.
    [$.struct_update_spread, $.map_update_spread],
    // `x is sql.Error.Closed`: after `is`, a lowercase name is a pattern
    // that binds it (the compiler's error) or a file qualifying a variant
    // until the `.` after it decides.
    [$._case_pattern, $.qualified_variant],
    // `x is sql.Error.Closed` and `x is Shape.Circle`: an `is` test ends
    // its expression, so a `.` after a dotted name is the name's next
    // segment or a field read of the test until the token after decides.
    [$.qualified_variant],
    // `kit.record! Point` at the top level: a qualified keyword is a
    // keyword declaration's or a field access until the `!` or the name
    // after it decides.
    [$.keyword_declaration, $._expression],
    // `if P{x:, y:} = p then`: a punned field is a struct literal's field or a
    // struct pattern's until the `=` after the `}` decides.
    [$.struct_construction, $.pattern_field],
    // `x as T` is an ascription, or a pattern named `T` read in its
    // expression spelling, until an `=` after it decides.
    [$._expression_as_pattern, $.ascription_expression, $.unary_expression],
    [$._expression_as_pattern, $.ascription_expression],
    [$._expression_as_pattern, $.binary_expression, $.ascription_expression],
    [$._simple_type, $._expression_as_pattern],
    [$.lambda, $._expression_as_pattern, $.ascription_expression],
    [$._expression, $._expression_or_statement],
    [$._expression, $._callable_expression],
    [$._expression, $._lambda_body_expression],
    [$._callable_expression, $._lambda_body_expression],
    [$._lambda_body_expression, $._expression, $._callable_expression],
    [$._expression, $.destructuring_binding],
    [$.destructuring_binding, $.struct_pattern],
    [$.function_definition, $._simple_type, $._struct_name],
    [$.function_definition, $.qualified_variant, $._struct_name],
    [$._lambda_body_expression, $._struct_name],
    [$._case_pattern, $._struct_name],
    [$._lambda_body_expression, $._expression, $._struct_name],
    [$._case_pattern, $.qualified_variant, $._struct_name],
    [$._expression, $.qualified_variant, $._struct_name],
    [$._expression, $._struct_name],
    [$._expression, $.enum_pattern, $._callable_expression],
    [$.enum_pattern, $._callable_expression],
    // `self(...)` is the pattern `self(p)` or the construction `self(x)`
    // wherever a pattern may be read as an expression; what follows the
    // `)` decides, as for `Type(...)` above.
    [$.self_type, $.self_expression],
    [$.list, $.list_pattern],
    // `if [.., z] = xs` and `if [.., z] == xs`: a bare `..` is a list
    // pattern's rest or a list literal's spread until the `=` or `==` decides.
    [$.list_pattern, $._collection_items],
    // A `..` at the start of a bracket literal's element is its spread or,
    // before an operator, the value at the field the literal is written at
    // (`[.. |> List.reverse()]`), until what follows it decides; the spread
    // wins where both read (current_value's dynamic precedence).
    [$.current_value, $.list_pattern, $._collection_items],
    [$.current_value, $._collection_items],
    // `if a or b then` is the boolean `or` of two names, and `if A or B = v`
    // an or pattern, until the `=` or the `then` decides.
    [$._case_pattern, $._expression],
    [$.destructuring_binding, $._expression, $._case_pattern],
    // `sql.Error.Closed` after `if` or in a case arm is the pattern or the
    // expression it looks like, until the `=` or `->` decides.
    [$._expression, $.qualified_variant],
    // `fn sql.Error.` starts a function named through an interface or a
    // lambda whose parameter is `sql.Error.V(n)`, until the `->` decides.
    [$.function_definition, $.qualified_variant],
    [$._expression, $.pattern_field],
    [$.destructuring_binding, $.pattern_field],
    [$.destructuring_binding, $._expression, $.pattern_field],
    [$.module_path],
    [$.lambda_parameter, $._expression],
    // A single `_import_body` covers all import shapes (bare module, single
    // name shorthand `path.Type`, drill-through `path.Type.{...}`, flat
    // selective `path.{...}`). The shorthand-vs-drill and shorthand-vs-flat
    // overlaps share the `module_path .` prefix; GLR resolves them once the
    // token after `.` (a type_identifier vs `{`) and the trailing
    // `.import_names` are seen.
    [$._import_body],
    // `type` declarations vs trailing `.member` lookups; surfaced by the
    // same expanded LR(1) lookahead as the import conflict above.
    [$._simple_type],
    // `case` arms `.Variant [ ...`: parser can't tell whether dot_variant is
    // a complete case-pattern (followed by a `[...]` list pattern at
    // _case_pattern) or the prefix of a list-variant pattern. Resolved at
    // GLR runtime — both are valid until the closing `]` decides.
    [$._expression, $.list_pattern],
    // `Date"..."` (PascalCase tagged literal): the parser reads a
    // type_identifier and must decide whether to reduce it to a
    // standalone `_expression` (the type) or shift toward
    // `tagged_type_string` expecting an immediate `"`. Snake_case
    // (`sql"..."`) doesn't need this because the lexer scans in
    // no-skip mode after a non-type identifier; declaring conflicts
    // against the upstream rules where the type_identifier is read
    // forces tree-sitter's GLR to keep the tagged_type_string path
    // alive past the type_identifier so the immediate-quote can win.
    [$._expression, $.tagged_type_string],
    [$._expression, $.tagged_type_triple_string],
    [$._expression, $.raw_tagged_string],
    [$._simple_type, $.tagged_type_string],
    [$._simple_type, $.raw_tagged_string],
    [$._callable_expression, $.tagged_type_string],
    [$._callable_expression, $.raw_tagged_string],
    // `instant.Instant` in type position vs `instant.Foo` as an
    // expression-level field access: the parser can't disambiguate
    // from one symbol of lookahead. Where _type is expected
    // (return type, parameter type, …) qualified_type wins; where
    // _expression is expected, type_field_access takes over.
    [$._expression, $.qualified_type],
    [$.enum_variant],
    // `Ok(n) = r` is a pattern_binding unless an `else` follows its value.
    [$.pattern_binding, $._else_binding_pattern],
    // `{y:, x: _c}`: an anonymous struct (a struct pattern with `as`) and a
    // destructure stay alive until the `=` decides.
    [$.anon_struct, $.destructuring_binding],
    // `((a, b) as inner, c) = pair`: a destructure's nested pattern reads as
    // the expression it is spelled as until the `=` decides.
    [$._destructuring_subpattern, $._expression],
    // `Kv{"a" => 1} else` after a binding's value: a literal in a pattern
    // reads as an expression too (_case_pattern's literals), so it is a
    // destructure's, a pattern's or an expression until what follows decides.
    [$._destructuring_subpattern, $._expression, $._case_pattern],
    // `fn` starts a declaration or a lambda. A declaration's name is
    // followed by its `(` or `<`, a lambda's parameter by `,`, `:`, `=` or
    // `->`; until then a capitalized or dotted name reads both ways
    // (`fn Point.show(` is an impl-qualified declaration, `fn Point(n) ->`
    // a lambda taking a Point apart).
    [$.function_definition, $._simple_type],
    // `fn p: (Int, Int) -> ...`: a lambda parameter's tuple type and a
    // function type read the same until what follows the `->` decides, as
    // the Go parser decides it (parseParamPattern).
    [$.tuple_type, $.function_type],
    // A parameter written as its type alone, `fn f((Int, String))` or
    // `fn f({x: Int})`, reads as a tuple or struct pattern too until what
    // follows decides; where both stand the type wins (_type_only_parameter).
    // `fn mod.Type` starts a function named through an interface or a
    // lambda taking a `mod.Type`, until the `(` or the `->` decides.
    [$._type_only_element, $.anon_struct_type_field],
    [$._type_only_element, $._simple_type, $._case_pattern],
    [$.qualified_type],
    [$.function_definition, $.qualified_type],
    // A line below an arm's `->` is a statement of the arm's body or the
    // next arm, until its `->` decides, as the Go parser's startsCaseArm
    // decides it; and a line below a binding's `else` an arm or a body
    // statement, until the `->` decides.
    [$.arm_block],
    [$._case_pattern, $._expression, $.arm_block],
    [$._expression, $.arm_block],
    [$.else_arm, $._expression],
    [$._else_arm_pattern, $._expression],
    [$.body, $.else_arms],
    [$.interface_method],
    [$._expression_or_statement, $.else_binding],
  ],

  rules: {
    // A `#!` interpreter line, allowed only as the file's first line, so a
    // script runs as `./hi.nomi`. The compiler's lexer skips it.
    source_file: $ => seq(optional($.shebang), statements($, $._top_item)),

    shebang: _ => token(seq('#!', /.*/)),

    _item: $ => choice(
      $.decorated_item,
      $.derive_conformance,
      $.once_binding,
      $.function_definition,
      $.extern_func_definition,
      $.extern_type_definition,
      $.type_definition,
      $.struct_definition,
      $.enum_definition,
      $.type_alias,
      $.interface_definition,
      $.impl_block,
      $.test_declaration,
      $.group_declaration,
      $.import_statement,
      $.import_block,
      $._expression_or_statement,
    ),

    // A top-level item: any item, or a keyword declaration, which starts
    // nothing in a body.
    _top_item: $ => choice($.keyword_declaration, $._item),

    // A declaration by the general rule
    // `[pub] keyword name [(params)] [-> type] [raw body]`, whose keyword
    // the grammar does not know: `phrase cart_items(count: Int) `...``,
    // `noun item `...``. Two names in a row at the top level start nothing
    // else; a line break between them ends a statement, as in the Go
    // parser. The body may carry a tag, which the Go parser reads and the
    // analysis refuses on `phrase` and `noun`.
    keyword_declaration: $ => prec.right(seq(
      optional($._visibility),
      field('keyword', $.identifier),
      field('name', $.identifier),
      optional($.parameters),
      optional(seq('->', field('return_type', $._type))),
      optional(field('body', choice($.raw_string, $.raw_tagged_string))),
    )),

    // Visibility marker: `pub` makes a top-level declaration part of
    // the module's public surface. Wrapped as an explicit `pub` rule so
    // tree-sitter treats it as an anonymous keyword token (matching
    // `extern`, `once`, `fn`, etc.) rather than a free-standing
    // identifier reachable through `_expression_or_statement`.
    pub: $ => 'pub',

    // A visibility modifier: `pub`, or the contextual keyword `private`
    // (private_keyword), the one first modifier of a declaration.
    _visibility: $ => choice($.pub, $.private_keyword),

    // `export fn`: a top-level function a host calls by name. A rule of its
    // own for the same reason as `pub`.
    export: $ => 'export',

    attached_test_prompt: $ => {
      // A prompt body is a block: it may declare local types and functions
      // (`//! type TraceId String`).
      const item = choice(
        $.import_statement,
        $.import_block,
        $.function_definition,
        $.type_definition,
        $.struct_definition,
        $.enum_definition,
        $.type_alias,
        $.interface_definition,
        $.impl_block,
        $.derive_conformance,
        $._expression_or_statement,
      );
      // As in a block, a statement ends at a line break or a semicolon. With
      // the separator optional, `x is Err(.V{})` could also read as `x is
      // Err` followed by a second statement `(.V{})`.
      const separator = repeat1(choice(';', $._statement_end));
      return seq(
        $.attached_comment_test_prompt_marker,
        field('body', item),
        repeat(seq(separator, field('body', item))),
        optional(separator),
        $._attached_test_prompt_group_end,
      );
    },

    decorated_item: $ => prec.right(seq(
      repeat1($.attached_test_prompt),
      choice(
        $.once_binding,
        $.function_definition,
        $.extern_func_definition,
        $.extern_type_definition,
        $.type_definition,
        $.struct_definition,
        $.enum_definition,
        $.type_alias,
        $.interface_definition,
        $.impl_block,
      ),
    )),

    _decorated_inherent_item: $ => prec.right(seq(
      repeat1($.attached_test_prompt),
      choice(
        $.once_binding,
        $.function_definition,
        $.extern_func_definition,
      ),
    )),

    // Once binding: once name = expression
    //               once name: T = expression  (type annotation optional)
    //               pub once name [: T] = expression  (publicly exported)
    once_binding: $ => seq(
      optional($._visibility),
      'once',
      field('name', choice($.identifier, $.type_identifier)),
      optional(seq(':', field('type', $._type))),
      '=',
      field('value', $._expression),
    ),

    // Import
    //
    // A leading `pub` re-exports every item the import selects from this
    // file, under its local name:
    //   pub import some_mod.{a, b}
    //   pub import some_mod.{Helper as Helpr}
    import_statement: $ => seq(optional($.pub), 'import', $._import_body),

    // Import block: `import` alone on its line, one entry per line below,
    // then `end` — bundles multiple imports into a single statement. Entries
    // use the same `_import_body` shape as a standalone import. Commas
    // appear only inside an entry's selective name list (`mod.{a, b}`).
    // `pub import` alone re-exports every entry.
    import_block: $ => seq(
      optional($.pub),
      'import',
      typeBody($, $._import_body),
    ),

    // The body of an import (everything after the `import` keyword), shared by
    // import_statement and import_block. Covers every shape:
    //   path                      (file namespace)
    //   path as alias             (file namespace alias)
    //   path.name                 (single-name selective)
    //   path.Owner.Member         (a member through its owner: `std::iter.Iter.loop`)
    //   path.{Names}, path.Owner.{Names}
    //   path: Type                (selector-list selective)
    //   path: Owner.Type          (single-name owner selective)
    //   path: Owner.{Names}       (owner selective)
    //   path: {Names}             (flat selective)
    // plus an optional `as` alias. The `.` boundary is the
    // owner/member boundary inside the declaration selector; `::`, written
    // with no space before it, joins module-path segments inside
    // `module_path`.
    _import_body: $ => seq(
      $.module_path,
      optional(choice(
        $.import_selector,
        seq(token.immediate('.'), choice(
          $.import_names,
          seq(
            $._import_member,
            repeat(seq(token.immediate('.'), $._import_member)),
            optional(seq(token.immediate('.'), $.import_names)),
          ),
        )),
      )),
      optional(seq('as', choice($.identifier, $.type_identifier))),
    ),

    module_path: $ => seq(
      $._import_path_segment,
      repeat(seq(token.immediate('::'), $._import_path_segment)),
    ),

    // A file named by its full path where a file qualifier stands, outside
    // an import: `db::posts.post_by_id(1)`, `views::admin::users.UserDetail`,
    // `db::schema.Kind.Active`. Two or more lowercase segments joined by
    // `::`; a `.member` always follows it. It is a `module_path` node, as an
    // import's path is.
    _full_module_path: $ => seq(
      $.identifier,
      repeat1(seq(
        token.immediate('::'),
        choice($.identifier, alias($._import_path_keyword, $.identifier)),
      )),
    ),

    _import_path_segment: $ => choice(
      alias('..', $.relative_import_parent),
      $.identifier,
      $.type_identifier,
      alias($._import_path_keyword, $.identifier),
    ),

    _import_path_keyword: _ => token(prec(-1, /and|as|assert|begin|break|case|continue|dbg|defer|else|end|enum|export|extern|fn|for|if|impl|import|in|interface|is|must|not|once|opaque|or|pub|refute|return|self|setup|struct|subtype|tap|test|then|todo|try|type(alias)?|unreachable|when|where|with/)),

    import_selector: $ => prec.right(seq(
      ':',
      commaSep1($.import_selector_clause),
    )),

    import_selector_clause: $ => choice(
      $.import_names,
      prec.right(1, seq(
        choice($.identifier, $.type_identifier),
        repeat(seq(token.immediate('.'), choice($.identifier, $.type_identifier))),
        token.immediate('.'),
        $.import_names,
      )),
      prec(-1, $.import_selector_path),
    ),

    import_selector_path: $ => prec.right(seq(
      choice($.identifier, $.type_identifier),
      repeat(seq(token.immediate('.'), choice($.identifier, $.type_identifier))),
    )),

    import_value_selector: $ => $.identifier,

    // One `.`-joined member after the path: an owner type, a variant or a
    // value, as in `std::iter.Iter.loop` or `results.Result.Ok`.
    _import_member: $ => choice($.type_identifier, $.import_value_selector),

    import_names: $ => seq('{', commaSep1(choice($.import_self, $.import_entry)), '}'),

    // `self` inside a selective brace list lifts the LHS of the brace
    // group: `import path.{self, X, Y}` also binds `path` (the module);
    // `import path.Enum.{self, X, Y}` also binds `Enum` (the type).
    // No alias — it's a marker, not a name.
    import_self: $ => 'self',

    // One name in a selective-import brace list:
    //   Name
    //   Name as Local
    import_entry: $ => seq(
      choice($.identifier, $.type_identifier),
      repeat(seq('.', choice($.identifier, $.type_identifier))),
      optional(seq('as', choice($.identifier, $.type_identifier))),
    ),

    // Functions
    function_definition: $ => prec.right(seq(
      optional(choice($._visibility, $.export)),
      optional('impl'),
      'fn',
      choice(
        seq(
          field('impl_interface', choice(
            $.type_identifier,
            seq(choice($.identifier, $.type_identifier), token.immediate('.'), $.type_identifier),
          )),
          token.immediate('.'),
          field('name', choice($.identifier, $.type_identifier)),
        ),
        field('name', choice(
          $.identifier,
          $.type_identifier,
        )),
      ),
      optional($.type_parameters),
      $.parameters,
      optional(seq('->', field('return_type', $._type))),
      optional($.where_clause),
      $.body,
    )),

    // Host declarations
    extern_func_definition: $ => prec(1, seq(
      optional($._visibility),
      optional('impl'),
      $.host_keyword,
      'fn',
      choice(
        seq(
          field('impl_interface', choice(
            $.type_identifier,
            seq(choice($.identifier, $.type_identifier), token.immediate('.'), $.type_identifier),
          )),
          token.immediate('.'),
          field('name', choice($.identifier, $.type_identifier)),
        ),
        field('name', choice($.identifier, $.type_identifier)),
      ),
      optional($.type_parameters),
      $.parameters,
      optional(seq('->', field('return_type', $._type))),
      optional($.where_clause),
    )),

    // Host type — opaque runtime-provided type, its own functions and
    // `once` bindings in its body:
    //   pub host type Instant end
    //   pub host type Int
    //       pub host fn abs(n: Int) -> Int
    //   end
    extern_type_definition: $ => seq(
      optional($._visibility),
      $.host_keyword,
      'type',
      field('name', $.qualified_type_identifier),
      optional($.type_parameters),
      optional($.where_clause),
      $.type_body,
    ),

    parameters: $ => seq('(', commaSep($.parameter), ')'),

    // A function-definition parameter is either a plain name or an
    // irrefutable destructuring pattern (tuple, struct/typed-struct,
    // distinct/single-variant-enum), each optionally annotated with a
    // type and/or given a default. The Go parser accepts the same shapes
    // and a self-typing rule lets a type-named pattern omit `: Type`; the
    // grammar only needs to parse the shapes — refutability is the
    // checker's job. The pattern rules are reused from the `case`-arm
    // grammar (`tuple_pattern`/`struct_pattern`/`enum_pattern`).
    parameter: $ => choice(
      seq(
        field('name', $._param_pattern),
        optional(seq(':', $._type)),
        optional(seq('=', $._expression)),
      ),
      field('type', choice(
        $._type_only_parameter,
        alias($._type_only_function_type, $.function_type),
      )),
    ),

    // A parameter written as its type alone in a form no pattern is spelled
    // as, `fn f(Vector<Int>)`, `fn f(http.Request)`, which binds nothing. A
    // bare `type_identifier` is `_param_pattern`'s. A lambda's parameter
    // takes no function type alone: `fn (A) -> B` is a lambda taking an `A`.
    //
    // Inside the parentheses of a tuple or function type, a bare name reads
    // as a tuple pattern's element too, `(Int, String)`, so its elements are
    // `_type_only_element`, whose bare name has the pattern's precedence;
    // the two readings stay alive until what follows decides, and where both
    // stand the type wins, as in the Go parser (parseParamPattern).
    _type_only_parameter: $ => choice(
      $.generic_type,
      $.qualified_type,
      alias($._type_only_tuple_type, $.tuple_type),
      alias($._type_only_anon_struct_type, $.anon_struct_type),
      $.conjunction_type,
    ),

    _type_only_tuple_type: $ => prec.dynamic(5, prec(3, seq(
      '(',
      $._type_only_element,
      repeat1(seq(',', $._type_only_element)),
      ')',
    ))),

    _type_only_anon_struct_type: $ => prec.dynamic(5, prec(2, seq(
      '{',
      alias($._type_only_anon_struct_type_field, $.anon_struct_type_field),
      repeat(seq(',', alias($._type_only_anon_struct_type_field, $.anon_struct_type_field))),
      optional(','),
      '}',
    ))),

    _type_only_anon_struct_type_field: $ => seq(
      field('name', $._field_identifier),
      ':',
      field('type', $._type_only_element),
    ),

    _type_only_function_type: $ => prec.right(3, seq(
      '(',
      commaSep($._type_only_element),
      ')',
      '->',
      $._type,
    )),

    _type_only_element: $ => choice(prec(2, $.type_identifier), $._type),

    // The destructuring shapes admitted in parameter position (fn + lambda).
    // A bare `_` wildcard and bare `identifier` are the plain-name forms. A
    // bare `type_identifier` is a parameter written as its type alone,
    // `fn stats(Request)`, which binds nothing.
    _param_pattern: $ => choice(
      $.identifier,
      '_',
      $.type_identifier,
      $.tuple_pattern,
      $.struct_pattern,
      $.map_pattern,
      $.list_pattern,
      $.enum_pattern,
      alias($._param_or_pattern, $.or_pattern),
      alias($._param_as_pattern, $.as_pattern),
    ),

    // `.L(n) or .R(n)` in parameter position, whose alternatives together
    // match every argument.
    _param_or_pattern: $ => prec.left(2, seq(
      field('alternative', $._param_pattern),
      'or',
      field('alternative', $._param_pattern),
    )),

    // `(a, b) as pair` in parameter position: the parameter's pattern and a
    // name for the whole argument. The name is as_pattern's.
    _param_as_pattern: $ => prec.left(1, seq(
      field('pattern', $._param_pattern),
      'as',
      field('name', choice($.identifier, $.type_identifier)),
    )),

    type_parameters: $ => seq('<', commaSep1($.type_parameter), '>'),
    // Generic headers introduce type-parameter names, each with an optional
    // default type (`Route<P = Unit>`). Bounds live in a following `where`
    // clause (`fn f<T>(x: T) -> T where T: Display`).
    type_parameter: $ => seq(
      field('name', $.type_parameter_identifier),
      optional(seq('=', field('default', $._type))),
    ),

    qualified_type_identifier: $ => prec.left(seq(
      $.type_identifier,
      repeat(seq(token.immediate('.'), $.type_identifier)),
    )),

    // Struct field: `name: Type [= default]`, or `name = default`, whose
    // type comes from the default. Fields are newline-separated (no comma),
    // matching the Go parser's parseStructBody.
    field_definition: $ => seq(
      field('name', $._field_identifier),
      choice(
        seq(':', field('type', $._type), optional(seq('=', $._expression))),
        seq('=', $._expression),
      ),
    ),

    // Comma'd field, used for struct-shaped enum-variant payloads
    // (`Rect {w: Float, h: Float = 1.0}`). Kept separate from declaration
    // fields so payload fields may carry trailing commas. `prec(3)` outranks
    // `anon_struct_type_field` (prec 2) so the payload-with-default form wins
    // over an anon-struct-type payload (`Name {…}` vs `Name <anon struct
    // type>`).
    variant_field: $ => prec(3, seq(
      $._field_identifier,
      choice(
        seq(':', $._type, optional(seq('=', $._expression))),
        seq('=', $._expression),
      ),
      optional(','),
    )),

    // Type — distinct-type wrapper or zero-sized marker, then its body:
    //   pub type Foo Inner end          → distinct over Inner
    //   pub type Foo (T, U) end         → tuple-distinct
    //   pub type Foo end                → zero-sized
    // Struct and enum forms are separate top-level rules
    // (struct_definition, enum_definition).
    //
    // Modifier order: `pub`? `opaque`? `type` or `subtype`. `opaque` is
    // only valid on distinct types (those with an `Inner` representation);
    // the analyzer enforces. `subtype` declares a subtype of the types
    // after its name, which `and` joins.
    //
    // The inner type is `_distinct_inner_type` (not the full `_type`):
    // the Go parser only admits TYPE_IDENT / IDENT / LPAREN starts there.
    // The body holds the rule and the type's own functions and `once`
    // bindings (`type_body`).
    type_definition: $ => seq(
      optional($._visibility),
      optional('opaque'),
      choice('type', 'subtype'),
      field('name', $.qualified_type_identifier),
      optional($.type_parameters),
      optional(seq(
        $._distinct_inner_type,
        // A subtype's parents after the first, or the rest of the
        // intersection a `type` wraps:
        // `subtype PositiveInt NonNegativeInt and NonZeroInt`.
        repeat(seq('and', $._distinct_inner_type)),
        // Bounds on the type parameters:
        // `subtype Sorted<T> List<T> where T: Comparable`.
        optional($.where_clause),
      )),
      $.type_body,
    ),

    // The body of a `type`, a `subtype` or a `host type`: its rule, then
    // its own functions and `once` bindings, one per line, then `end`;
    // `end` on the header's line when it has none. The Go parser admits a
    // rule only as the first line, and none in a host type's body.
    type_body: $ => typeBody($, choice(
      $.when_rule,
      $.function_definition,
      $.extern_func_definition,
      $.once_binding,
    ), $._decorated_inherent_item),

    // A rule: `when` and the function from the type to Bool that every
    // value satisfies, a lambda or a function's name, as a line of a
    // type's body (`when fn p -> p >= 1`).
    when_rule: $ => seq('when', field('rule', $._expression)),

    // The type expressions admitted as a distinct type's RHS — everything
    // except `self` and an anonymous struct type (`struct` owns record
    // types; anon structs remain reachable in nested positions like tuple
    // elements and generic args).
    _distinct_inner_type: $ => choice(
      $._simple_type,
      $.qualified_type,
      $.generic_type,
      $.function_type,
      $.tuple_type,
    ),

    // Struct — nominal record type with named fields, one per line below
    // its header, then `end`.
    struct_definition: $ => seq(
      optional($._visibility),
      optional('opaque'),
      'struct',
      field('name', $.qualified_type_identifier),
      optional($.type_parameters),
      optional($.where_clause),
      $.struct_body,
    ),

    // Struct bodies hold newline-separated fields, a rule, which the Go
    // parser admits only after every field, and the type's own functions
    // and `once` bindings. Interface impls, derives, and tests stay outside
    // the type.
    struct_body: $ => typeBody($, choice(
      $.field_definition,
      $.when_rule,
      $.function_definition,
      $.extern_func_definition,
      $.once_binding,
    ), $._decorated_inherent_item),

    // Enum — sum type. Variants are always one per line; no `|` separators.
    enum_definition: $ => seq(
      optional($._visibility),
      optional('opaque'),
      'enum',
      field('name', $.qualified_type_identifier),
      optional($.type_parameters),
      optional($.where_clause),
      $.enum_body,
    ),

    enum_body: $ => typeBody($, choice(
      $.enum_variant,
      $.function_definition,
      $.extern_func_definition,
      $.once_binding,
    ), $._decorated_inherent_item),

    // One enum variant. Payload shapes:
    //   embeds Other            → embedded variant
    //   Name {f: T, g: U = d}   → struct payload (comma'd fields)
    //   Name Type               → positional payload
    //   Name                    → bare
    enum_variant: $ => seq(
      choice(
        seq('embeds', $._type),
        seq(field('name', $.type_identifier), '{', repeat(alias($.variant_field, $.field_definition)), '}'),
        prec.dynamic(1, seq(field('name', $.type_identifier), $._enum_payload_type)),
        field('name', $.type_identifier),
      ),
    ),

    // Type alias — `typealias Name Target`, `typealias Pair<T> (T, T)`,
    // `typealias Sortable<T> List<T> where T: Comparable`, or `typealias
    // Name A and B` (an intersection, or a bound list in `where T: Name`
    // positions).
    type_alias: $ => prec.right(seq(
      optional($._visibility),
      'typealias',
      field('name', $.qualified_type_identifier),
      optional($.type_parameters),
      field('type', $._type),
      optional($.where_clause),
    )),

    // Interface
    //
    // Interface bodies hold functions only: `interface_method`, a plain
    // `fn ...` declaration (signature-only = required; with a body =
    // default method), optionally prefixed with the contextual `open`
    // keyword to mark a default as overridable (without `open`, defaults
    // are final), and optionally `extern` for host-backed defaults.
    // `open` is a CONTEXTUAL keyword in Nomi — it only carries meaning
    // inside an interface body. Because the literal string appears *only*
    // inside this rule, tree-sitter's keyword extraction won't elevate it
    // to a global reserved word; outside an interface body it continues to
    // lex as a plain identifier, so user code with a local named `open`
    // keeps working.
    interface_definition: $ => seq(
      optional($._visibility),
      'interface',
      field('name', $.type_identifier),
      optional($.type_parameters),
      optional($.where_clause),
      typeBody($, $.interface_method),
    ),

    interface_method: $ => seq(
      optional('open'),
      optional(choice('extern', $.host_keyword)),
      'fn',
      field('name', choice($.identifier, $.type_identifier)),
      optional($.type_parameters),
      $.parameters,
      optional(seq('->', field('return_type', $._type))),
      optional($.where_clause),
      // A required function has no body, so the line below it is the next
      // member or the interface's `end`: as the Go parser's
      // interfaceBodyFollows decides, a body never starts with a line that
      // starts a function.
      optional(field('body', alias($._interface_method_body, $.body))),
    ),

    _interface_method_body: $ => {
      const separator = repeat1(choice(';', $._statement_end));
      const run = seq($._item, repeat($.decorated_item));
      const first = choice(
        $.derive_conformance,
        $.once_binding,
        $.type_definition,
        $.struct_definition,
        $.enum_definition,
        $.type_alias,
        $.interface_definition,
        $.impl_block,
        $.import_statement,
        $.import_block,
        $._expression_or_statement,
      );
      return choice(
        'end',
        seq(separator, optional(seq(first, repeat($.decorated_item), repeat(seq(separator, run)), optional(separator))), 'end'),
      );
    },

    // Function-level `where` clause:
    //   where T: Comparable, K: Hashable and Equatable
    // Constrains a type variable already in scope without re-declaring it. It
    // sits after the return type, on the header's line or on a line of its
    // own below it, before the body.
    // `where` is a hard keyword.
    where_clause: $ => prec.right(seq(
      'where',
      $.where_constraint,
      repeat(seq(',', $.where_constraint)),
    )),

    // One `Name: Bound [and Bound]*` entry in a where clause. The bound list
    // is conjunctive (AND), the same form used by generic `where` clauses.
    // `self` as the name bounds the implementing type for one interface
    // default (`where self: Display`).
    where_constraint: $ => seq(
      field('name', choice($.type_parameter_identifier, $.self_type)),
      ':',
      $._type,
    ),

    // Top-level `impl` block. `impl Iface for Type` implements one interface
    // for one type. `impl Iface` gives an interface its own functions; the
    // grammar accepts any type there, and the checker refuses one that is
    // not an interface.
    //   impl Shape                   (items below, then `end`)
    //   impl Display for Type        (items below, then `end`)
    //   impl<T> Iter for List<T> where T: Bound
    //   impl Display for Conn end
    // `self` is parsed as a type expression inside item signatures so the
    // analyzer can reject concrete uses with a targeted diagnostic.
    impl_block: $ => seq(
      'impl',
      optional($.type_parameters),
      choice(
        prec(1, seq(
          field('interface', $._type),
          'for',
          field('receiver', $._type),
          optional($.where_clause),
          $._impl_body,
        )),
        prec(1, seq(
          field('receiver', $._type),
          optional($.where_clause),
          $._impl_body,
        )),
      ),
    ),

    _impl_body: $ => typeBody($, choice($.function_definition, $.extern_func_definition, $.once_binding), $.decorated_impl_item),

    // `test "name"`, or `test "name", pattern` binding the group's setup
    // value with any irrefutable pattern (`db`, `(a, b)`, `{a:, b:}`), its
    // body below and `end`.
    test_declaration: $ => seq(
      'test',
      field('name', $.string),
      optional(seq(',', field('pattern', $._param_pattern))),
      $.body,
    ),

    // The compiler rejects a group without a name; the grammar accepts it,
    // so an editor keeps highlighting `group` as a keyword and the body as a
    // group's.
    group_declaration: $ => seq(
      alias($._group_keyword, 'group'),
      optional(field('name', $.string)),
      $.group_body,
    ),

    // A group holds at most one each of its `clock`, `boot` and `setup` lines
    // and its tests, in any order: the lines run in a fixed order whatever
    // their position. The compiler rejects a second `clock`, `boot` or
    // `setup`; the grammar accepts it, so an editor keeps highlighting.
    group_body: $ => seq(
      repeat(choice($.clock_block, $.boot_block, $.setup_block, $.test_declaration, $.group_subtests)),
      'end',
    ),

    // `subtests rows, pattern` in a group holds the group's lines
    // and tests and runs them once per row, with the pattern bound to it.
    // The compiler rejects anything beside it in the group and a second one
    // inside it; the grammar accepts both, so an editor keeps highlighting.
    group_subtests: $ => seq(
      alias($._subtests_keyword, 'subtests'),
      field('rows', $._expression),
      ',',
      field('pattern', $._param_pattern),
      optional(seq(',', field('name', $._expression))),
      field('body', $.group_body),
    ),

    // `clock Clock.Virtual` selects the clock each test runs under.
    clock_block: $ => seq(
      'clock',
      field('clock', $._expression),
    ),

    // `boot server.boot(startup())`: the expression that boots the app each
    // test reads its fields from, normally a call of an entry file's boot.
    boot_block: $ => seq(
      'boot',
      field('boot', $._expression),
    ),

    // `setup expr` or `setup begin ... end`: its value is what a test's
    // pattern binds.
    setup_block: $ => seq(
      'setup',
      field('body', $._expression),
    ),

    // Top-level derive declaration. The interface is synthesized
    // structurally by the compiler.
    //   derive Equatable for Point
    //   derive Comparable for Box<T> where T: Comparable
    //   derive ToJson for User with #ToJson.Options{rename_all: Json.Case.Camel}
    derive_conformance: $ => prec.right(seq(
      'derive',
      optional($.type_parameters),
      field('interface', $._type),
      'for',
      field('receiver', $._type),
      optional(seq('with', field('options', $._expression))),
      optional($.where_clause),
    )),

    // One item inside an impl block: a `fn` / `pub fn` / `host fn` /
    // `pub host fn` / `once` / `pub once`.
    _impl_item: $ => choice(
      $.function_definition,
      $.extern_func_definition,
      $.once_binding,
    ),

    decorated_impl_item: $ => prec.right(seq(
      repeat1($.attached_test_prompt),
      $._impl_item,
    )),

    // Types
    _type: $ => choice(
      $.self_type,
      $.conjunction_type,
      $._simple_type,
      $.qualified_type,
      $.generic_type,
      $.function_type,
      $.tuple_type,
      $.anon_struct_type,
    ),

    // Enum positional payloads (`Some T`) stay on the variant name's line:
    // the enum body ends a variant at a line break (`_statement_end`), so
    // adjacent bare variants (`A` newline `B`) are two variants.
    _enum_payload_type: $ => choice(
      $._enum_payload_simple_type,
      // `Io io.Error`: a type named through its file.
      $.qualified_type,
      $._enum_payload_generic_type,
      $._enum_payload_function_type,
      $._enum_payload_tuple_type,
      $._enum_payload_parenthesized_type,
    ),

    _enum_payload_simple_type: $ => prec(1, seq(
      $.type_identifier,
      repeat(seq(token.immediate('.'), $.type_identifier)),
    )),

    _enum_payload_generic_type: $ => prec(2, seq(
      $.type_identifier,
      '<',
      commaSep1($._type),
      '>',
    )),

    _enum_payload_function_type: $ => prec.right(3, seq(
      '(',
      commaSep($._type),
      ')',
      '->',
      $._type,
    )),

    _enum_payload_tuple_type: $ => seq(
      '(',
      $._type,
      repeat1(seq(',', $._type)),
      ')',
    ),

    // `Num (Int)` / `Num ((Int) -> Int)`: one payload type in parentheses,
    // which the Go parser reads as the type itself (there are no 1-tuples).
    _enum_payload_parenthesized_type: $ => seq(
      '(',
      $._type,
      ')',
    ),

    // Module-qualified type: `instant.Instant`, `calendar.Date`. The
    // module prefix is lowercase (identifier); the type is PascalCase
    // (type_identifier). Trailing `.TypeIdentifier` segments cover
    // nested members (e.g. enum variants reached by dot, matching the
    // pattern `Status.Open` would use). Distinct from `_simple_type`
    // (PascalCase-only chain) and from `type_field_access` (which is
    // an expression-level rule).
    qualified_type: $ => prec.left(seq(
      choice($.identifier, alias($._full_module_path, $.module_path)),
      token.immediate('.'),
      $.type_identifier,
      repeat(seq(token.immediate('.'), $.type_identifier)),
    )),

    // `self` is a reserved keyword in type position — denotes the
    // implementing type inside interface signatures. Lowercase: matches the uniformly-lowercase keyword
    // space (`fn`, `pub`, `loop`, ...). Captured by a dedicated rule so
    // syntax highlighting can mark it as a keyword rather than a type
    // name.
    self_type: $ => 'self',

    // `Priced and Costed`: an interface conjunction, a value type and a
    // `where` bound (and what `typealias Name A and B` names). Left
    // associative, so `A and B and C` nests to the left.
    conjunction_type: $ => prec.left(seq($._type, 'and', $._type)),

    type_parameter_identifier: $ => seq(
      $.type_identifier,
    ),

    _simple_type: $ => prec(1, seq(
      $.type_identifier,
      repeat(seq(token.immediate('.'), $.type_identifier)),
    )),

    // `Map<K, V>`, or a module-qualified one: `tasks.Task<Int>`.
    generic_type: $ => prec(2, seq(
      choice($.type_identifier, $.qualified_type),
      '<',
      commaSep1($._type),
      '>',
    )),

    function_type: $ => prec.right(3, seq(
      '(',
      commaSep($._type),
      ')',
      '->',
      $._type,
    )),

    // `(A, B)`; `(A, B) -> C` is a function type, by the `->` after the `)`.
    // Its precedence is function_type's, so where a `->` may follow the
    // tuple (a lambda parameter's annotation, `fn p: (Int, Int) -> p.first`)
    // both readings stay alive (the conflict above) until what follows the
    // `->` decides.
    tuple_type: $ => prec(3, seq(
      '(',
      $._type,
      repeat1(seq(',', $._type)),
      ')',
    )),

    // Anonymous struct type, `{x: Int, y: Int}`, as its value is written —
    // appears in any type-expression slot (function parameter type,
    // distinct-type tuple element, generic type argument, struct field type).
    // Field types are full type expressions; no defaults (`=`) are allowed in
    // type position. It has at least one field.
    anon_struct_type: $ => prec(2, seq(
      '{',
      $.anon_struct_type_field,
      repeat(seq(',', $.anon_struct_type_field)),
      optional(','),
      '}',
    )),

    anon_struct_type_field: $ => seq(
      field('name', $._field_identifier),
      ':',
      field('type', $._type),
    ),

    // A body: the statements on the lines below its header, then `end`;
    // `end` on the header's line is the empty body (`fn noop() end`).
    body: $ => choice('end', seq(bodyStatements($), 'end')),

    // A block expression, `begin`, its statements below and `end`.
    begin_block: $ => seq('begin', $.body),

    // A lambda, `fn params -> body`. A body on the `->`'s line runs to the
    // end of its expression, a `|>` included: `fn s -> f(s) |> g()` pipes
    // inside the body. An `->` that ends its line takes the lines below, to
    // `end`. A parameter's annotation is a full type, so `fn f: (Int) -> Int
    // -> f(1)` reads the function type `(Int) -> Int` whole before the
    // lambda's own `->`. A body on the `->`'s line may also discard its
    // expression, `fn i -> _ = send(i)`, the binding a body below would hold.
    lambda: $ => choice(
      prec.right(3, seq(
        'fn',
        optional(commaSep1($.lambda_parameter)),
        '->',
        field('body', choice(
          prec(2, $._expression),
          alias($._lambda_discard, $.binding),
        )),
      )),
      prec(3, seq(
        'fn',
        optional(commaSep1($.lambda_parameter)),
        '->',
        field('body', $.body),
      )),
    ),

    // The pipe stage `x |> then fn v -> body` applies the lambda to the
    // piped value. Its lambda's body ends at the next `|>` of the pipeline,
    // so it is parsed from `_lambda_body_expression`, which has no pipe; a
    // body below the `->`, closed by `end`, keeps a pipe inside it. `x |> then &f(a, &1)` applies a
    // capture, which ends with its body.
    then_stage: $ => seq('then', optional($.question), choice(
      field('lambda', alias($._then_lambda, $.lambda)),
      field('capture', $.capture),
    )),

    // The pipe stage `x |> tap fn v -> body` runs the lambda (or capture, or
    // the function `x |> tap io.print` names) on the piped value and passes
    // the value on. Its lambda is a `then` lambda: the body ends at the next
    // `|>`.
    tap_stage: $ => seq('tap', choice(
      field('lambda', alias($._then_lambda, $.lambda)),
      field('capture', $.capture),
      field('function', $._tap_function_name),
    )),

    // A function's name: `log_it`, `io.print`, `Log.info`, perhaps in
    // parentheses, `(concurrent)`, as `nomi fmt` writes a name that ending
    // its line would make a keyword.
    _tap_function_name: $ => choice(
      $.identifier,
      $.type_identifier,
      alias($._tap_qualified_name, $.field_access),
      alias($._tap_parenthesized_name, $.paren_expression),
    ),
    _tap_parenthesized_name: $ => seq('(', $._tap_function_name, ')'),
    _tap_qualified_name: $ => prec.left(12, seq($._tap_function_name, token.immediate('.'), $._field_identifier)),

    // A call body is preferred over ending the lambda early: without it,
    // `then fn v -> io.print(v)` parsed as `(x |> then fn v -> io).print(v)`.
    _then_lambda: $ => choice(
      prec.right(3, seq(
        'fn',
        optional(commaSep1($.lambda_parameter)),
        '->',
        field('body', choice(
          prec(2, choice(prec.dynamic(1, $.call_expression), $._lambda_body_expression)),
          alias($._then_lambda_discard, $.binding),
        )),
      )),
      prec(3, seq(
        'fn',
        optional(commaSep1($.lambda_parameter)),
        '->',
        field('body', $.body),
      )),
    ),

    // `_ = expr`, a lambda's body on its `->`'s line that discards its
    // value. In a `then` lambda the value ends at the next `|>`. The name is
    // an identifier, so that `_` stays one in `fn x -> _`, where a `'_'`
    // token would take it; the compiler admits only `_` here.
    _lambda_discard: $ => prec.right(-1, seq($.identifier, '=', $._expression)),
    _then_lambda_discard: $ => prec.right(-1, seq(
      $.identifier,
      '=',
      prec(2, choice(prec.dynamic(1, $.call_expression), $._lambda_body_expression)),
    )),

    _lambda_body_expression: $ => choice(
      $.identifier,
      $.current_value,
      $.type_identifier,
      $.dot_variant,
      $.field_accessor,
      $.integer,
      $.float,
      $.decimal,
      $.percent,
      $.codepoint,
      $.string,
      $.triple_string,
      $.raw_string,
      $.tagged_type_string,
      $.tagged_type_triple_string,
      $.raw_tagged_string,
      $.boolean,
      $.list,
      $.begin_block,
      $.lambda,
      $.if_expression,
      $.case_expression,
      $.concurrent_block,
      $.struct_construction,
      $.map_construction,
      $.anon_struct,
      $.struct_update,
      $.typed_list,
      $.call_expression,
      $.field_access,
      $.type_field_access,
      alias($.lambda_body_unwrap_expression, $.unwrap_expression),
      alias($.lambda_body_try_expression, $.try_expression),
      $.lambda_body_binary_expression,
      alias($.lambda_body_is_expression, $.is_expression),
      alias($.lambda_body_ascription_expression, $.ascription_expression),
      $.lambda_body_range_expression,
      $.lambda_body_unary_expression,
      $.dbg_expression,
      $.todo_expression,
      $.unreachable_expression,
      $.paren_expression,
      $.tuple_expression,
      $.return_statement,
      $.break_statement,
      $.continue_statement,
    ),

    // A lambda parameter mirrors a function-definition parameter: a plain
    // name or an irrefutable destructuring pattern, with optional type
    // annotation and default. Reuses `_param_pattern` so distinct/struct/
    // tuple destructuring is available in lambdas exactly as in `fn`.
    lambda_parameter: $ => choice(
      seq(
        field('name', $._param_pattern),
        optional(seq(':', $._type)),
        optional(seq('=', $._expression)),
      ),
      field('type', $._type_only_parameter),
    ),

    // A field of an anonymous struct, `x: 1`, or punned, `x:`, which is
    // `x: x`.
    anon_struct_field: $ => prec(1, seq($._field_identifier, ':', optional($._expression))),

    // A struct literal with no type name, `{x: 1, y: 2}`: the struct its
    // position expects, or an anonymous struct. A `{` always opens data. As
    // a struct pattern's expression spelling (`Ok({a:, ..}) = r`) it takes
    // the pattern's trailing `..` after a field; `{..}` alone is
    // struct_update's bare spread.
    anon_struct: $ => prec(6, seq(
      '{',
      structPatternFields($, $.anon_struct_field, false),
      '}',
    )),

    map_entry: $ => prec(2, seq($._expression, '=>', $._expression)),

    // Struct update by spread: `{..base, f: v}` — copy `base`, override the
    // named fields. The result takes the spread head's type, so no type name is
    // written, and `..` at the first position inside the brace is the whole
    // distinction from `anon_struct` (`{f: v}`).
    //
    // A collection literal takes spreads anywhere; a struct update does not.
    // Its order is pure notation, and base-then-overrides is the only order
    // under which "a later field wins" reads correctly. So: exactly one
    // spread, and it is the FIRST element. `{a: 1, ..b}` and `{..a, ..b}`
    // are not accepted here and land in ERROR recovery,
    // matching the Go parser's `struct spread ".." must be the first element`.
    //
    // A comma follows the spread and each field but the last, whose comma is
    // optional, as in every other brace literal.
    // `{..base}` alone is a struct update, as the Go parser reads it, over
    // the map literal it also spells (dynamic precedence).
    struct_update: $ => prec.dynamic(11, prec(6, seq(
      '{',
      $.struct_update_spread,
      repeat(seq(',', $.struct_update_field)),
      optional(','),
      '}',
    ))),

    // The spread element. `head` is a full expression, matching the Go parser,
    // which calls `parseExpr(1)` after the `..` exactly as the list spread does
    // — so `{..config, tag: "x"}`, `{..f(x), a: 1}` and `{..a.b, c: 2}` all
    // parse here and the checker, not the grammar, decides what is a struct.
    // A `..` with no head (`{.., city: "NYC"}`) is the bare spread: the value
    // already at the field or key the literal is written at. The token after
    // it, a `,` or the closing `}`, decides it.
    struct_update_spread: $ => prec.right(seq('..', optional(field('head', $._expression)))),

    map_update_spread: $ => prec.right(seq('..', optional(field('head', $._expression)))),

    // A field in an update, shaped like `struct_construction`'s field: it may
    // be punned, `{..base, x:}` meaning `x: x`.
    struct_update_field: $ => seq(field('field_name', $._field_identifier), ':', optional($._expression)),

    // Expression / statement catch-all for function bodies
    _expression_or_statement: $ => choice(
      $.binding,
      $.as_binding,
      $.defer_statement,
      $.with_statement,
      $.pattern_assertion_binding,
      $.else_binding,
      $.pattern_binding,
      $.assertion,
      $.subtests_statement,
      $.return_statement,
      $.break_statement,
      $.continue_statement,
      $.destructuring_binding,
      $._expression,
    ),

    // `assert Ok(value) = parse()`: an assertion that a pattern matches,
    // binding its names. The pattern is read in its expression spelling, as
    // else_binding's is (`_` lexes as an identifier there), so it never
    // competes with the expression an ordinary assertion starts with:
    // `assert (1, 2) == (1, 2)` and `assert Some(1) == Some(1)` stay
    // comparisons, and the `=` alone decides.
    pattern_assertion_binding: $ => seq(
      'assert',
      field('pattern', $._expression),
      '=',
      field('value', $._expression),
    ),

    // A binding whose pattern can fail, and what runs when it does: its
    // value on the `else`'s line (`Some(e) = m else return 0`), or on the
    // lines below, to `end`, a body or case arms over the value that did not
    // match (`Err(e) -> return Err(e)`).
    //
    // The pattern is read in its expression spelling, as a case arm's escape
    // hatch reads one: `Some(e)` and `.Some(e)` are calls, `Ok((w, h))` a call
    // of a tuple, `[first, ..rest]` a bracket literal,
    // `#.Valid{addr, score}` a struct construction. An expression statement is never followed by `=`, so the
    // `=` commits to this rule without making a statement-leading pattern
    // compete with the expression it looks like. A bare name is left out: it
    // always matches, and admitting it would let `x = if c then a else b`
    // read its `else` as this rule's. A map pattern (`{"k" => v}`), a
    // struct pattern with no type name (`.{a, b}`) and a tuple of names are a
    // destructuring_binding that an `else` follows.
    //
    // Its dynamic precedence outranks pattern_binding's: where `else` is not
    // valid it lexes as an identifier, so `Some(e) = m` followed by the
    // statements `else` and `{ ... }` is a reading that has no error too.
    else_binding: $ => prec.dynamic(2, seq(
      choice(
        seq(
          field('pattern', $._else_binding_pattern),
          '=',
          field('value', $._expression),
        ),
        field('binding', $.destructuring_binding),
      ),
      'else',
      field('else', choice($.body, $.else_arms, $._expression)),
    )),

    // A binding whose variant or struct pattern always matches, so it has no
    // `else`: `Day(n) = d`, `#Point{x, y} = p`. The pattern is read in its
    // expression spelling, as else_binding's is. Without this rule `Day(n) =
    // d` read as two statements, `Day` and the destructure `(n) = d`; the
    // dynamic precedence keeps that reading from winning.
    pattern_binding: $ => prec.dynamic(1, seq(
      // `.L(n) or .R(n) = t`: alternatives that together always match,
      // spelled as the boolean `or` of their expression spellings.
      field('pattern', choice($.call_expression, $.struct_construction, $.binary_expression)),
      '=',
      field('value', $._expression),
    )),

    // A binding whose pattern ends in `as name`: `(x, y) as both = pair`,
    // `Some(n) as m = find() else return 0`. The pattern is read in its
    // expression spelling, as else_binding's is, so a statement-leading
    // pattern never competes with the expression it looks like; an
    // expression statement is never followed by `as`, so the `as` commits.
    // A struct pattern with no type name is an anon_struct (`.{x: _c, y} as p`).
    as_binding: $ => prec.right(seq(
      field('pattern', alias($._expression_as_pattern, $.as_pattern)),
      '=',
      field('value', $._expression),
      optional(seq('else', field('else', choice($.body, $.else_arms, $._expression)))),
    )),

    _else_binding_pattern: $ => choice(
      $.call_expression,
      $.list,
      $.tuple_expression,
      $.struct_construction,
      // `.A(n) or .B(n) = e else ...`: alternatives in their
      // expression spelling, which is the boolean `or`.
      $.binary_expression,
    ),

    else_arms: $ => armsBody($, $.else_arm),

    // An else arm is a case arm whose pattern is not a tuple, a literal or a
    // headless `{...}`: below an `else` a body and arms are both possible,
    // and the static precedence that makes a case arm's `(a, b)` a
    // tuple_pattern would make a body's `(80, 24)` or `{addr: "", score: 0}`
    // a pattern too. Those patterns still parse, through the expression
    // escape a case arm has.
    else_arm: $ => choice(
      prec.dynamic(20, seq(
        $._else_arm_pattern,
        optional(seq('when', $._expression)),
        '->',
        $._arm_body,
      )),
      seq(
        $._expression,
        optional(seq('when', $._expression)),
        '->',
        $._arm_body,
      ),
    ),

    _else_arm_pattern: $ => prec(2, choice(
      $.identifier,
      $.type_identifier,
      seq($.type_identifier, repeat1(seq(token.immediate('.'), $.type_identifier))),
      $.qualified_variant,
      $.dot_variant,
      '_',
      // Patterns that name their type, `.Valid{addr}`, `Check.Valid{addr}`
      // and `Kvs{"k" => v}`.
      alias($._named_struct_pattern, $.struct_pattern),
      alias($._named_map_pattern, $.map_pattern),
      $.enum_pattern,
      $.list_pattern,
      alias($._else_arm_or_pattern, $.or_pattern),
      alias($._else_arm_as_pattern, $.as_pattern),
    )),

    // `Err(.Empty) or Err(.Blank) ->`, an else arm's alternatives.
    _else_arm_or_pattern: $ => prec.left(2, seq(
      field('alternative', $._else_arm_pattern),
      'or',
      field('alternative', $._else_arm_pattern),
    )),

    // `Err(.NotFound) as e ->`. Its pattern is an else arm's, not any case
    // pattern, for the reason else_arm gives.
    _else_arm_as_pattern: $ => prec.left(1, seq(
      field('pattern', $._else_arm_pattern),
      'as',
      field('name', choice($.identifier, $.type_identifier)),
    )),

    binding: $ => prec(-1, choice(
      seq($.identifier, '=', choice($.assertion, $._expression)),
      seq($._field_identifier, ':', $._type, '=', choice($.assertion, $._expression)),
    )),

    // `defer call(...)`, or the error-only `defer on error call(...)`.
    // `on error` is one token, so `on` stays a name elsewhere, and in
    // `defer on(x)`.
    defer_statement: $ => seq(
      'defer',
      optional(field('on_error', $.on_error)),
      field('call', $._expression),
    ),

    on_error: _ => token(prec(1, seq('on', /[ \t]+/, 'error'))),

    assertion: $ => prec.right(1, seq(
      choice('assert', 'refute'),
      field('value', $._expression),
    )),

    bare_assertion: $ => choice('assert', 'refute'),

    // `subtests rows, pattern`, its body and `end`: the body runs once per
    // row, with the pattern bound to it. `subtests rows, pattern, name` names
    // each row with a String expression that reads the pattern's bindings.
    // The stage form, `rows |> subtests pattern`, is the same statement with
    // the pipe's source as its rows; it ends its pipeline.
    subtests_statement: $ => choice(
      seq(
        alias($._subtests_keyword, 'subtests'),
        field('rows', $._expression),
        ',',
        field('pattern', $._param_pattern),
        optional(seq(',', field('name', $._expression))),
        field('body', $.body),
      ),
      prec.left(6, seq(
        field('rows', $._expression),
        '|>',
        alias($._subtests_stage_keyword, 'subtests'),
        field('pattern', $._param_pattern),
        optional(seq(',', field('name', $._expression))),
        field('body', $.body),
      )),
    ),

    destructuring_binding: $ => choice(
      // Tuple: (x, y) = expr. A distinct type over a tuple is taken
      // apart by its name, Pair(x, y) = expr, as an enum pattern.
      seq(
        '(',
        commaSep1(choice(
          field('binding', choice($.identifier, '_')),
          field('pattern', $._destructuring_subpattern),
        )),
        ')',
        '=',
        field('value', $._expression),
      ),
      // Struct: {name:, age:} = expr  or  {name: n, ..} = expr. A
      // punned field, `name:`, binds the field's name. Its fields are an
      // anonymous struct's, a binding or a nested pattern spelled as the
      // expression it looks like, so the struct and the destructure read
      // alike until the `=` decides.
      seq(
        '{',
        structPatternFields($, $.anon_struct_field, false),
        '}',
        '=',
        field('value', $._expression),
      ),
      // Map: {key => binding, ...} = expr, or Kvs{...} = expr — flat
      // destructure binding the value at each key. Keys are expressions
      // (string/int/tuple/bool/...).
      seq(
        choice('{', seq(field('type', $._struct_name), token.immediate('{'))),
        commaSep1(seq($._expression, '=>', choice(
          field('binding', choice($.identifier, '_')),
          field('pattern', $._destructuring_subpattern),
        ))),
        '}',
        '=',
        field('value', $._expression),
      ),
    ),

    // A destructure's nested pattern other than a name, in its expression
    // spelling: `((a, b) as inner, c) = pair`, `{x: Some(a), y:} = q else
    // ...`, `{"k" => (a, b)} = m`.
    _destructuring_subpattern: $ => choice(
      alias($._expression_as_pattern, $.as_pattern),
      $.call_expression,
      $.tuple_expression,
      $.list,
      $.struct_construction,
      $.map_construction,
      $.anon_struct,
      // A literal or a bare variant a field must equal, `{x: 0, y:} = p else
      // ...` or `{done: True, n:} = s else ...`, which only a binding with
      // `else` can use.
      $.integer,
      $.float,
      $.decimal,
      $.percent,
      $.codepoint,
      $.string,
      $.boolean,
      $.type_identifier,
      $.type_field_access,
      $.dot_variant,
    ),

    return_statement: $ => prec.right(seq('return', optional(seq($._same_line, $._expression)))),
    break_statement: $ => prec.right(seq('break', optional(seq($._same_line, $._expression)))),
    continue_statement: $ => 'continue',

    // Expressions
    _expression: $ => choice(
      $.identifier,
      $.current_value,
      alias($._full_module_path, $.module_path),
      $.placeholder,
      $.capture,
      $.self_expression,
      $.type_identifier,
      $.dot_variant,
      $.field_accessor,
      $.integer,
      $.float,
      $.decimal,
      $.percent,
      $.codepoint,
      $.string,
      $.triple_string,
      $.raw_string,
      $.tagged_type_string,
      $.tagged_type_triple_string,
      $.raw_tagged_string,
      $.boolean,
      $.list,
      $.begin_block,
      $.lambda,
      $.if_expression,
      $.case_expression,
      $.concurrent_block,
      $.struct_construction,
      $.map_construction,
      $.anon_struct,
      $.struct_update,
      $.typed_list,
      $.call_expression,
      $.field_access,
      $.type_field_access,
      $.unwrap_expression,
      $.binary_expression,
      $.is_expression,
      $.ascription_expression,
      $.range_expression,
      $.unary_expression,
      $.pipe_expression,
      $.try_expression,
      $.dbg_expression,
      $.todo_expression,
      $.unreachable_expression,
      $.paren_expression,
      $.tuple_expression,
      $.return_statement,
      $.break_statement,
      $.continue_statement,
      alias($._expression_as_pattern, $.as_pattern),
    ),

    // `P as name` where a pattern is read in its expression spelling: the
    // left side of a binding, a pattern assertion, an arm that took the
    // expression reading, and a pattern nested in one
    // (`Some((a, b) as p) as m = opt`). No expression is followed by `as`,
    // so only a pattern reads this way.
    _expression_as_pattern: $ => prec.left(1, seq(
      field('pattern', $._expression),
      'as',
      field('name', choice($.identifier, $.type_identifier)),
    )),

    // Literals
    integer: $ => token(choice(
      /[0-9][0-9_]*/,
      /0x[0-9a-fA-F][0-9a-fA-F_]*/,
      /0b[01][01_]*/,
      /0o[0-7][0-7_]*/,
    )),

    // `3.14`, `1.5e3`, or an exponent with no fraction: `1e20`.
    float: $ => token(choice(
      /[0-9][0-9_]*\.[0-9][0-9_]*([eE][+-]?[0-9][0-9_]*)?/,
      /[0-9][0-9_]*[eE][+-]?[0-9][0-9_]*/,
    )),

    // Decimal literal: integer-or-fractional mantissa + a single d/D suffix
    // (e.g. 1.50d, 5d, 1_000.00d, 1.50D). No exponent notation — 1.5e3d is a
    // float 1.5e3 followed by ident d. Longest-match makes this win over
    // float/integer for the suffixed forms.
    decimal: $ => token(prec(2, /[0-9][0-9_]*(\.[0-9][0-9_]*)?[dD]/)),

    // Percent literal: a base-10 integer or fractional number with no
    // exponent and a `%` right after it (250%, 12.5%, 1_000%), the number
    // divided by 100. Longest-match makes this win over float/integer.
    percent: $ => token(prec(2, /[0-9][0-9_]*(\.[0-9][0-9_]*)?%/)),

    // ASCII codepoint literal: `'a'`, `'\n'`, `'\''`, `'\u{7F}'`. One
    // character or one escape between single quotes. The escapes are the
    // string escapes with `'` in place of `"`; they share the
    // `escape_sequence` node so highlighters treat both alike. The grammar
    // admits any one character; the Nomi lexer rejects one outside ASCII.
    codepoint: $ => seq(
      "'",
      choice(
        alias(token.immediate(/[^'\\\n]/), $.codepoint_content),
        alias(token.immediate(seq('\\', choice('n', 'r', 't', '\\', "'", /u\{[0-9a-fA-F]+\}/))), $.escape_sequence),
      ),
      token.immediate("'"),
    ),

    string: $ => seq(
      '"',
      repeat(choice(
        $.string_content,
        $.string_interpolation,
        $.escape_sequence,
      )),
      '"',
    ),

    // Triple-quoted string body: like `string`, `${...}` is an
    // interpolation slot. Backslash is literal — the Nomi lexer does no
    // escape processing in triple strings except `\${`, which the
    // external scanner keeps inside `triple_string_content`, so
    // `escape_sequence` is intentionally omitted from the body's choice set.
    triple_string: $ => seq(
      '"""',
      repeat(choice(
        $.triple_string_content,
        $.string_interpolation,
      )),
      '"""',
    ),

    // Raw backtick string. No `${...}` parsing, no escape processing —
    // backslash is literal, `\${` keeps its backslash. Body is one big
    // `raw_string_content` span emitted by the external scanner.
    raw_string: $ => seq(
      '`',
      optional($.raw_string_content),
      '`',
    ),

    // PascalCase tagged single-line: `<Tag>"..."`. The tag is a
    // type_identifier (its `impl TaggedLiteral` block backs the literal);
    // tagged literals are PascalCase-only. Split into its own rule
    // because tree-sitter's lexer chooses its lex state per
    // parser-position, and the no-skip state needed for the immediate
    // `"` lookahead doesn't activate after `type_identifier` when both
    // tags share one rule. `prec.right(1, ...)` resolves the
    // shift/reduce conflict — after the parser reads a
    // type_identifier, it could either reduce to a standalone
    // `_expression` (just the type) or shift toward
    // `tagged_type_string` expecting an immediate `"`. Without the
    // bias, tree-sitter picks reduce and `Date"..."` parses as
    // `(type_identifier)(string)`.
    tagged_type_string: $ => prec.right(1, seq(
      field('tag', $.type_identifier),
      alias(token.immediate('"'), '"'),
      repeat(choice(
        $.string_content,
        $.string_interpolation,
        $.escape_sequence,
      )),
      '"',
    )),

    // PascalCase tagged triple: `<Tag>"""..."""`. Same shift-bias as
    // the single-line variant above.
    tagged_type_triple_string: $ => prec.right(1, seq(
      field('tag', $.type_identifier),
      alias(token.immediate('"""'), '"""'),
      repeat(choice(
        $.triple_string_content,
        $.string_interpolation,
      )),
      '"""',
    )),

    // Raw-tagged backtick string: `<Tag>`...``. The tag is a PascalCase
    // type_identifier (its `impl TaggedLiteral` block backs the literal),
    // captured as a node so highlighters can pick it out.
    raw_tagged_string: $ => prec.right(1, seq(
      field('tag', $.type_identifier),
      alias(token.immediate('`'), '`'),
      optional($.raw_string_content),
      '`',
    )),

    // string_content / triple_string_content are produced by the
    // external scanner (see `src/scanner.c`). The scanner consumes
    // characters up to the next boundary (`"`, `\`, or `${` for
    // single-quoted strings; `"""` or `${` for triple-quoted strings) and
    // emits a single token. Doing this in C side-steps tree-sitter's
    // LR error recovery, which would otherwise treat a bare `{`
    // mid-string as an interpolation start and diverge from the lexer
    // in `lexer/lexer.go`. `#`, `#{`, `$` and `$$` are ordinary text.
    //
    // raw_string_content stops only at the closing backtick; it does
    // not treat `${` or `\` specially, matching the lexer's raw mode
    // (no interpolation, backslash is literal text).
    string_interpolation: $ => seq('${', $._expression, '}'),
    // `\${` writes a literal `${`; `\$` is valid only before `{`.
    escape_sequence: $ => token.immediate(seq('\\', choice('n', 'r', 't', '\\', '"', '${', /u\{[0-9a-fA-F]+\}/))),

    boolean: $ => choice('true', 'false'),

    // A `..` where an operand goes, followed by no operand: the value
    // already at the field or key of an update it is written in
    // (`visits: .. + 1`, `street: rename(..)`). A bare `..` at the start of
    // a literal's element is its spread instead, so this one ranks below
    // every spread.
    current_value: $ => prec.dynamic(-1, prec(-1, '..')),

    // A `..` with no tail (`[t, ..]`) is the bare spread: the list already at
    // the field or key the literal is written at.
    list: $ => seq('[', optional($._collection_items), ']'),

    paren_expression: $ => seq('(', $._expression, ')'),

    // A tuple, `(a, b)`: a comma at the top level of parentheses. One
    // expression in them is a paren_expression.
    tuple_expression: $ => seq(
      '(',
      $._expression,
      repeat1(seq(',', $._expression)),
      optional(','),
      ')',
    ),

    // Control flow
    //
    // `if c then` ending its line is the block form: each branch's
    // statements on the lines below, `else` or `else if c then` starting a
    // line, and one `end` that closes the chain. Anything after `then` on
    // its line makes the `if` one inline expression with no `end`, whose
    // `else` branch extends as far right as an expression does
    // (`if c then a else b`).
    if_expression: $ => ifForms($, seq('if', field('condition', choice($.if_match_condition, $._expression)))),

    // A block `if`'s branch: the statements below its `then` or `else`.
    _if_branch: $ => bodyStatements($),

    // `else if c then` starting a line, and its branch below.
    else_if_clause: $ => seq(
      'else',
      'if',
      field('condition', choice($.if_match_condition, $._expression)),
      'then',
      optional(field('consequence', alias($._if_branch, $.block))),
    ),

    // `else` alone on its line, and its branch below.
    else_clause: $ => seq('else', optional(field('body', alias($._if_branch, $.block)))),

    // The pattern may be read in its expression spelling, as a case arm's
    // escape reads it, with its `or` and `as`: in `if Shape.Circle(r) = s` the head `Shape.Circle`
    // is a type_field_access by static precedence before the `=` shows the
    // whole is a pattern. Where both readings parse, the pattern wins, by a
    // margin above what the literals of an expression reading add up to
    // (`{"a" => x} or {"b" => x}` holds two map constructions).
    if_match_condition: $ => choice(
      prec.dynamic(1000, seq(
        field('pattern', $._case_pattern),
        '=',
        field('value', $._expression),
      )),
      seq(
        field('pattern', choice(
          $.call_expression,
          // `Shape.A(n) or Shape.B(n)`, the boolean `or` of their spellings.
          $.binary_expression,
          alias($._expression_as_pattern, $.as_pattern),
        )),
        '=',
        field('value', $._expression),
      ),
    ),

    // Application field override, a statement: `with MyApp.logger = #Silent{}`.
    // It lasts to the end of the enclosing block. The target is an
    // owner-qualified field read, spelled `Type.field` or `file.Type.field`,
    // and is a `field_access` node so the field-access highlighting applies
    // unchanged.
    with_statement: $ => prec.right(seq(
      'with',
      field('target', alias($._app_field_target, $.field_access)),
      '=',
      field('value', $._expression),
    )),

    _app_field_target: $ => seq(
      choice(
        $.type_identifier,
        alias($._qualified_app_type, $.type_field_access),
      ),
      token.immediate('.'),
      $._field_identifier,
    ),

    _qualified_app_type: $ => seq(
      choice($.identifier, alias($._full_module_path, $.module_path)),
      token.immediate('.'),
      $.type_identifier,
    ),

    // The pipe stage `|> if then a else b`, whose condition is the piped
    // value.
    pipe_if_expression: $ => ifForms($, 'if'),

    // Concurrent block: `concurrent` ending its line, its body below and
    // `end` — structured concurrency scope. `Task.spawn(fn -> ...)` calls
    // inside the block spawn tasks tied to this scope; tasks must be awaited
    // before the block exits.
    concurrent_block: $ => seq(
      alias($._concurrent_keyword, 'concurrent'),
      field('body', $.body),
    ),

    case_expression: $ => prec(1, choice(
      // With scrutinee (`case x`, arms below): arms match patterns.
      seq('case', field('value', $._expression), armsBody($, $.case_branch)),
      // Scrutinee-less (`case` alone on its line): arms are boolean guard
      // EXPRESSIONS, not patterns. Splitting the two forms (rather than sharing
      // one branch with `choice(_case_pattern, _expression)`) keeps a guard
      // like `Float.is_nan(a)` from being parsed as a malformed `Type.Variant`
      // enum_pattern — there is no pattern alternative here to compete with it.
      // `_statement_end` ends an arm at a line break, so a body can't extend
      // into the next arm's pattern (`-1`, `.Some`, `[x]`, `(a, b)`).
      seq('case', armsBody($, $.guard_branch)),
    )),

    case_branch: $ => choice(
      prec.dynamic(20, seq(
        $._case_pattern,
        optional(seq('when', $._expression)),
        '->',
        $._arm_body,
      )),
      // The expression escape: a pattern spelled as the expression it looks
      // like. A struct pattern reaches here, since the construction it spells
      // wins over the pattern at its fields, so its `as` is read as an
      // as_binding's is (`#.Rect{w, h} as r when w == h -> r`).
      seq(
        $._expression,
        optional(seq('when', $._expression)),
        '->',
        $._arm_body,
      ),
    ),

    // A scrutinee-less arm. A piped `|> case { Some(n) as m -> ... }` reaches
    // here too, so an arm's guard may be a pattern with a `when` (`Some(n)
    // when n > 0 -> ...`), and its `as` is read as an as_binding's is.
    guard_branch: $ => seq(
      $._expression,
      optional(seq('when', $._expression)),
      '->',
      $._arm_body,
    ),

    // What follows an arm's `->`: an expression, or an assertion
    // (`Err(e) -> assert e == "x"`), which is a statement and not an
    // expression elsewhere, on the `->`'s line; or, when the `->` ends its
    // line, the statements below it up to the next arm or the `end` that
    // closes the arms (arm_block).
    _arm_body: $ => choice($.assertion, $._expression, $.arm_block),

    // An arm's body below its `->`: statements one per line, up to the line
    // that starts the next arm or the arms' `end`.
    arm_block: $ => seq(
      repeat1(choice(';', $._statement_end)),
      $._item,
      repeat(seq(repeat1(choice(';', $._statement_end)), $._item)),
    ),

    _case_pattern: $ => prec(2, choice(
      // A bare name or a literal has no precedence over the expression it
      // also reads as, so `if a or b then` stays the boolean `or`, and
      // `if Pt{x: 1} == w then` and `if (1, y) == w then` a comparison,
      // until the `=` or the `then` decides (the conflict with _expression).
      prec(0, $.identifier),
      $.type_identifier,
      // Qualified bare variant pattern: `Status.Open`, `Color.Red` (no
      // payload). Bare `Open` is the type_identifier alternative above; the
      // dotted form needs its own — `repeat1` requires a `.`, so it never
      // overlaps the bare one. (Payload forms are enum_pattern `Type.V(args)`
      // and struct_pattern `#Type.V{fields}`.)
      seq($.type_identifier, repeat1(seq(token.immediate('.'), $.type_identifier))),
      $.qualified_variant,
      $.dot_variant,
      prec(0, $.string),
      prec(0, $.integer),
      prec(0, $.float),
      prec(0, $.decimal),
      prec(0, $.percent),
      prec(0, $.codepoint),
      prec(0, $.boolean),
      '_',
      $.tuple_pattern,
      $.struct_pattern,
      $.map_pattern,
      $.enum_pattern,
      $.list_pattern,
      // String prefix pattern: "hello" + rest. Above the pattern's own
      // precedence, so after `is` the `+` continues the pattern.
      prec(3, seq($.string, '+', $.identifier)),
      // Negative literal: -1, -3.14, -1.50d, -25%
      seq('-', choice($.integer, $.float, $.decimal, $.percent)),
      $.or_pattern,
      $.as_pattern,
      // Parentheses only group: `(.A(n) as a) or (.B(n) as a)`.
      seq('(', $._case_pattern, ')'),
    )),

    // `A or B`: either alternative. `or` binds looser than every pattern
    // construct but `as`, so `A or B as x` names the whole value.
    or_pattern: $ => prec.left(2, seq(
      field('alternative', $._case_pattern),
      'or',
      field('alternative', $._case_pattern),
    )),

    // `P as name`: P, and a name for the whole value it matched. `as` binds
    // looser than every other pattern construct. The name admits a
    // type_identifier as an import's `as` does: the compiler rejects one, and
    // with `identifier` alone tree-sitter shares the name's lex state with the
    // enum payload's same-line tokens, whose leading `[ \t]+` then lands in the
    // name's span.
    as_pattern: $ => prec.left(1, seq(
      field('pattern', $._case_pattern),
      'as',
      field('name', choice($.identifier, $.type_identifier)),
    )),

    // A struct pattern, `{x:, y: pat}`, or one that names its type or
    // variant: `Point{x:, y:}`, `Shape.Circle{radius:}`, `.Circle{radius:}`.
    // A trailing `..` leaves the fields it does not name unmatched:
    // `User{name:, ..}`, `{..}`.
    struct_pattern: $ => prec(11, choice(
      seq('{', structPatternFields($, $.pattern_field, true), '}'),
      $._named_struct_pattern,
    )),

    _named_struct_pattern: $ => seq(field('type', $._struct_name), token.immediate('{'), optional(structPatternFields($, $.pattern_field, true)), '}'),

    // A map pattern, `{"k" => pat}` or `{}`, which matches every map, or one
    // that names a map-distinct type or a map-payload variant:
    // `Kvs{"k" => v}`, `.Obj{"k" => v}`. Each key is an expression, the key
    // the map must hold. Its first entry's `=>` tells it from a struct
    // pattern, whose fields are `name:`; `Name{}` is the struct pattern.
    map_pattern: $ => prec(11, choice(
      seq('{', commaSep($._map_pattern_entry), '}'),
      $._named_map_pattern,
    )),

    _named_map_pattern: $ => seq(field('type', $._struct_name), token.immediate('{'), commaSep1($._map_pattern_entry), '}'),

    _map_pattern_entry: $ => seq($._expression, '=>', $._case_pattern),

    // A struct pattern's field, `x: pat`, or punned, `x:`, which binds the
    // field's name. Its precedence is struct_construction's, so at the `,`
    // after `x:` in `if P{x:, y:} = p` neither reading wins statically and
    // both stay alive (the conflict above) until the `=` decides.
    pattern_field: $ => prec(10, seq(field('name', $._field_identifier), ':', optional($._case_pattern))),

    // A tuple pattern, `(a, b)`. One pattern in parentheses only groups.
    tuple_pattern: $ => seq(
      '(',
      $._case_pattern,
      repeat1(seq(',', $._case_pattern)),
      ')',
    ),

    // The `prec(11)` is applied per alternative rather than as an outer
    // `prec(11, choice(...))` wrapper: an outer wrapper makes tree-sitter
    // build a precedence-fragmented copy of the head's dotted-name states
    // that drops the `.` continuation in parameter position (no `case`-arm
    // `_expression` escape hatch there), so `Enum.Variant(x)` parameters
    // fail to parse.
    enum_pattern: $ => choice(
      // Bare `Type(args)` / `Variant(args)` and module-qualified
      // `Enum.Variant(args)` share one head, `_enum_pattern_head`. In a
      // `case` arm the spelling also matches the `_expression` escape hatch
      // (a call); the dynamic precedence, above the call's, keeps the
      // pattern reading there. Parameter position has no such fallback, so
      // the pattern grammar must accept the head directly.
      prec.dynamic(6, prec(11, seq($._enum_pattern_head, '(', commaSep($._case_pattern), ')'))),
      // `self(p)`: the implementor taken apart in an interface default
      // bounded by `where self: Distinct<T>`.
      prec(11, seq($.self_type, '(', commaSep($._case_pattern), ')')),
      // Dot-leading: .Variant(args)
      prec(11, seq($.dot_variant, '(', commaSep($._case_pattern), ')')),
      // Named through a file: sql.Error.Constraint(args)
      prec(11, seq($.qualified_variant, '(', commaSep($._case_pattern), ')')),
    ),

    // The head of `Type(args)` and `Enum.Variant(args)`: `_simple_type`'s
    // dotted name without its static precedence, which would otherwise
    // reduce `Some` to a pattern head before the `(` in
    // `if Some(c) == w then`. Without it the name stays a call's function
    // too, until the `==` or an `=` decides (the conflicts above).
    _enum_pattern_head: $ => seq(
      $.type_identifier,
      repeat(seq(token.immediate('.'), $.type_identifier)),
    ),

    // A variant named through the file that declares its type:
    // `sql.Error.Closed`, `geo.Deep.Enum.V`. The file is the module, every
    // segment but the last names the type, and the last is the variant.
    qualified_variant: $ => seq(
      field('module', choice($.identifier, alias($._full_module_path, $.module_path))),
      repeat1(seq(token.immediate('.'), $.type_identifier)),
    ),

    // A list pattern: `[a, b]`, `[head, ..tail]`, `[first, .., last]`,
    // `[first, ..mid, last]`, with a pattern or nothing after the `..`. The
    // compiler refuses a second `..`, and a rest before elements that is not
    // a name or `_`.
    list_pattern: $ => choice(
      seq(
        '[',
        optional(seq(
          choice(seq('..', optional($._case_pattern)), $._case_pattern),
          repeat(seq(',', choice(seq('..', optional($._case_pattern)), $._case_pattern))),
          optional(','),
        )),
        ']',
      ),
      // A list-variant pattern: .Variant[a, b, ..rest], Bag.Items[a],
      // shapes.Bag.Items[a, ..rest]
      seq(
        choice($.dot_variant, $._simple_type, $.qualified_variant),
        '[',
        optional(seq(
          choice(seq('..', optional($._case_pattern)), $._case_pattern),
          repeat(seq(',', choice(seq('..', optional($._case_pattern)), $._case_pattern))),
          optional(','),
        )),
        ']',
      ),
    ),

    // Operators
    // `in` is the membership test (`x in xs`), at `==`'s precedence. The
    // compiler rejects a chain with a comparison (`x in a < b`), which this
    // grammar reads by precedence.
    binary_expression: $ => binaryExpression($._expression),

    lambda_body_binary_expression: $ => binaryExpression($._lambda_body_expression),

    // `value is Pattern`: whether the value matches the pattern, as a `case`
    // arm's would. It binds like `==` (4), so `not x is P` negates the test
    // and `xs |> List.first() is Some(_)` tests the pipe's result. The pattern
    // holds an `or` only in parentheses (`kind is (.A or .B)`): a bare `or`
    // after it is the Boolean `or`, since `or_pattern` (2) binds below the
    // test. The compiler rejects a chain with a comparison (`a == b is P`,
    // `x is P == b`), which this grammar reads left to right.
    is_expression: $ => prec.left(4, seq(field('value', $._expression), 'is', field('pattern', $._case_pattern))),
    lambda_body_is_expression: $ => prec.left(4, seq(field('value', $._lambda_body_expression), 'is', field('pattern', $._case_pattern))),

    // `value as Type`: the value checked with the type as its expected
    // type. It binds like `|>` (6) and reads left to right with it, so
    // `xs |> Iter.to_list() as List<Int>` ascribes the whole pipeline. The
    // compiler rejects `a as T as U`, which this grammar reads left to right.
    ascription_expression: $ => prec.left(6, seq(field('value', $._expression), 'as', field('type', $._type))),
    lambda_body_ascription_expression: $ => prec.left(6, seq(field('value', $._lambda_body_expression), 'as', field('type', $._type))),

    // Range literal — bounded binary form only (`1..5`, `1..=5`).
    // Open-ended forms (`..5`, `1..`, `..`) were removed in favor of
    // `range.from(N)` / `range.naturals()` so that `..` can be the
    // unambiguous list-spread marker. Precedence sits between
    // pipe (6) and arithmetic (8) so `1+2..5+6` groups as
    // `(1+2)..(5+6)` and `1..5 == 1..5` as `(1..5) == (1..5)`.
    range_expression: $ => prec.left(7, seq($._expression, choice('..', '..='), $._expression)),
    lambda_body_range_expression: $ => prec.left(7, seq($._lambda_body_expression, choice('..', '..='), $._lambda_body_expression)),

    // Prefix unary operators: arithmetic negation (`-`) and bitwise not
    // (`~~~`) at prec 10, which binds tighter than binary `*`/`/` (9) and
    // `+`/`-` (8), so `-2 * 3` is `(-2) * 3` and `a - -b` is `a - (-b)`; and
    // logical `not` at prec 4, right-associative, as Python places it: it
    // takes everything down to `==` (`not a == b` is `not (a == b)`, `not x
    // |> f()` is `not (x |> f())`) and leaves `and` and `or` outside it.
    // Mirrors the Go parser, which represents each as a unary expression.
    unary_expression: $ => choice(
      prec(10, seq('-', $._expression)),
      prec(10, seq('~~~', $._expression)),
      prec.right(4, seq('not', $._expression)),
    ),
    lambda_body_unary_expression: $ => choice(
      prec(10, seq('-', $._lambda_body_expression)),
      prec(10, seq('~~~', $._lambda_body_expression)),
      prec.right(4, seq('not', $._lambda_body_expression)),
    ),
    // A pipe stage may start with `not`, which negates the stage's result:
    // `x |> not f() |> g()` is `(x |> not f()) |> g()`, so the stage binds
    // above `|>` (6).
    _not_stage: $ => prec.right(7, seq('not', choice($._expression, alias($._not_stage, $.unary_expression)))),
    pipe_expression: $ => prec.left(6, seq($._expression, '|>', choice($.bare_assertion, $.assertion, $._expression, alias($._not_stage, $.unary_expression), $.pipe_if_expression, $.then_stage, $.tap_stage))),
    dbg_expression: $ => prec.right(1, seq('dbg', optional(seq($._same_line, field('value', $._expression))))),
    // A placeholder for code not yet written, with its reason:
    // `todo "reason"`. The reason is a string literal; the compiler rejects
    // an interpolated one. A bare `todo` parses as an identifier.
    todo_expression: $ => prec.right(1, seq(alias($._todo_keyword, 'todo'), $._same_line, field('reason', choice($.string, $.triple_string, $.raw_string)))),
    // The program's claim that it never reaches a point:
    // `unreachable "reason"`. The reason is required and starts on the
    // keyword's line; the compiler rejects an interpolated one.
    unreachable_expression: $ => prec.right(1, seq('unreachable', $._same_line, field('reason', choice($.string, $.triple_string, $.raw_string)))),

    // The name a named struct literal or pattern starts with: `Point`,
    // `Shape.Circle`, `geo.Point`, `.Circle`.
    _struct_name: $ => choice(
      $.dot_variant,
      seq($.type_identifier, repeat(seq(token.immediate('.'), $.type_identifier))),
      seq(
        choice($.identifier, alias($._full_module_path, $.module_path)),
        repeat1(seq(token.immediate('.'), $.type_identifier)),
      ),
    ),

    // A struct literal that names its type, with the `{` against the name:
    // `Point{x: 1, y:}`, `geo.Point{x: 1, y: 2}`, a struct-shaped variant
    // `Shape.Circle{radius: 1.0}` or `.Circle{radius: 1.0}`. A punned field
    // (`Point{x:}`) means `x: x`. The literal with no name is `anon_struct`
    // (`{x: 1}`). It is also a struct pattern's expression spelling, so it
    // takes the pattern's trailing `..` (`assert User{name:, ..} = u`), which
    // the compiler refuses in a literal.
    struct_construction: $ => prec.dynamic(10, prec(10, seq(
      field('type', $._struct_name),
      token.immediate('{'),
      optional(structPatternFields($, seq(field('field_name', $._field_identifier), ':', optional($._expression)), true)),
      '}',
    ))),

    // A map literal, `{"a" => 1}` or the empty `{}`, or one that names a
    // map-distinct type or a map-payload variant: `Kvs{"a" => 1}`,
    // `.Obj{..}`, `Json.Obj{..}`. Its first entry's `=>` tells it from a
    // struct literal, whose fields are `name:`; `Name{}` is the struct
    // literal, which the compiler reads as the empty map when Name is a type
    // over one. Both forms take spreads anywhere among their entries
    // (`{..base, k => v}`, `{"a" => 1, ..m}`, `Scores{..m, k => v}`, the
    // named one for a type over a map); a `..` with no head
    // (`{.., k => v}`) is the map already at the field or key the literal is
    // written at.
    map_construction: $ => prec.dynamic(10, prec(10, choice(
      seq('{', commaSep(choice($.map_update_spread, $.map_entry)), '}'),
      seq(field('type', $._struct_name), token.immediate('{'), commaSep1(choice($.map_update_spread, $.map_entry)), '}'),
    ))),

    // The elements of a list, vector or set literal: expressions and `..`
    // spreads, comma-separated, a spread anywhere. A `..` with no head is the
    // bare spread.
    _collection_items: $ => seq(
      choice(seq('..', $._expression), '..', $._expression),
      repeat(seq(',', choice(seq('..', $._expression), '..', $._expression))),
      optional(','),
    ),

    // A bracket literal that names the type it builds: a type over a list,
    // a vector or a set, or a variant whose payload is one (`Items[1, 2,
    // 3]`, `Path[1]`, `JV.Arr[...]`, `.Arr[...]`), or the std collection
    // itself (`Vector[1, 2]`, `Set[..s, 3]`). The compiler decides which
    // collection it is.
    typed_list: $ => prec.dynamic(10, prec(10, seq(
      choice($.type_identifier, $.type_field_access, $.dot_variant),
      $.list,
    ))),

    _callable_expression: $ => choice(
      $.identifier,
      $.self_expression,
      $.type_identifier,
      $.dot_variant,
      $.field_access,
      $.type_field_access,
      $.call_expression,
      $.paren_expression,
    ),

    // Dot-leading variant shorthand: `.Variant`. At expression position
    // it's a bare construction; with a payload (call, struct, map, list
    // literal) it's reached via the surrounding rule that admits a
    // dot_variant as its prefix. At pattern position the same rule is
    // matched via _case_pattern / struct_pattern / enum_pattern's
    // dot-leading alternatives.
    dot_variant: $ => prec(11, seq('.', $.type_identifier)),

    // Field accessor shorthand: `.name`, `.address.city`, `.first`. A
    // function that reads the field(s) from its argument; a lower-case name
    // after the leading dot is a field (a tuple's items are the ordinals
    // `first`, `second`, ...), an upper-case one a `dot_variant`.
    field_accessor: $ => prec.right(11, seq(
      '.',
      $._field_identifier,
      repeat(seq(token.immediate('.'), $._field_identifier)),
    )),

    call_expression: $ => prec.dynamic(5, prec(10, seq(
      field('function', $._callable_expression),
      // Optional turbofish type arguments: `f<Int>(x)`, `Channel.new<Int>(4)`.
      // The trailing `>(` distinguishes it from a comparison chain
      // (`f < Int > (x)`) — that has no `(` immediately after the `>`.
      optional(field('type_arguments', seq('<', commaSep1($._type), '>'))),
      '(',
      // A named argument, `status: 404`, or punned, `status:`, which is
      // `status: status`.
      commaSep(choice(
        seq($.identifier, ':', optional($._expression)),
        $._expression,
      )),
      ')',
    ))),

    // `must Map.get(m, k)`, or a postfix `!`, `user.nickname!`: unwraps the
    // Result or Option of its operand. The prefix `must` binds as prefix `-`
    // does (10), so `must a.b` unwraps the field and `must a() + 1` adds to
    // the payload. The postfix `!` binds as tightly as a call or a field
    // access, so `a.b!.c` reads `(a.b)!.c`. `!=` is longer, so the lexer takes
    // it where both could stand.
    unwrap_expression: $ => choice(
      prec(12, seq(field('value', $._expression), $.bang)),
      prec(10, seq('must', field('value', $._expression))),
    ),
    lambda_body_unwrap_expression: $ => choice(
      prec(12, seq(field('value', $._lambda_body_expression), $.bang)),
      prec(10, seq('must', field('value', $._lambda_body_expression))),
    ),
    bang: _ => token.immediate('!'),
    // `try parse(text)`, or a postfix `?`, `parse(text)?`: on an Ok or a
    // Some the payload, and on an Err or a None the enclosing function
    // returns it. Each binds as `must` and `!` do. In a pipe, `x |> try f()`
    // and `x |> f()?` try the stage. After a lowercase name the `?` is the
    // name's (`identifier`), so a postfix try on a name is written
    // `(found)?`. Two in a row, `f()??`, parse as nested; the Go parser
    // refuses them, and `(f()?)?` is how Nomi writes it.
    try_expression: $ => choice(
      prec(12, seq(field('value', $._expression), $.question)),
      prec(10, seq('try', field('value', $._expression))),
    ),
    lambda_body_try_expression: $ => choice(
      prec(12, seq(field('value', $._lambda_body_expression), $.question)),
      prec(10, seq('try', field('value', $._lambda_body_expression))),
    ),
    question: _ => token.immediate('?'),

    field_access: $ => choice(
      prec(12, seq($.type_identifier, token.immediate('.'), $._field_identifier)),
      prec(11, seq($._expression, token.immediate('.'), $._field_identifier)),
    ),

    // `self` in expression position: inside an interface default bounded by
    // `where self: Distinct<T>`, the implementor's constructor (`self(x)`,
    // or `self` as a function value). The analyzer rejects it elsewhere,
    // including as a field-access object (`self.method(x)`).
    self_expression: _ => 'self',
    type_field_access: $ => choice(
      prec(11, seq($.type_identifier, token.immediate('.'), $.type_identifier)),
      prec(11, seq($._expression, token.immediate('.'), $.type_identifier)),
    ),

    // Identifiers
    _field_identifier: $ => prec(1, $.identifier),
    // A lowercase name, which may end in one `?`, the mark of a function
    // that returns Bool: `empty?(xs)`, `Int.even?`. A `?` written right
    // after a name is always the name's, so `found?` is a name and a try on
    // it is `(found)?`. The `?` is its own immediate token, never read across
    // a space, and its lexical precedence wins over `question` where both
    // could stand. A reserved word is a keyword token, not a `_name`, so
    // `then?` and `end?` are the word and the try operator.
    identifier: $ => seq($._name, optional($._name_mark)),
    _name_mark: _ => token.immediate(prec(1, '?')),
    _name: _ => /[a-z_][a-zA-Z0-9_]*/,
    // `&1`, `&2`, ...: a parameter of the capture around it.
    placeholder: $ => /&[1-9][0-9]*/,

    // A capture: `&` against a function's body, which is one postfix-level
    // operand: a call (`&Int.max(&1, 0)`), a parenthesized expression
    // (`&(&1 > 2)`) or a literal (`&#Point{x: &1}`, `&(&1, 0)`, `&[&1]`,
    // `&"id ${&1}"`, `&Sql"id = ${&1}"`).
    // It binds below a call and above every binary operator, so
    // `&f(&1)(2)` captures both calls and `&f(&1) + 1` adds to the capture.
    capture: $ => prec(10, seq('&', field('body', $._capture_body))),
    _capture_body: $ => prec(10, choice(
      $.call_expression,
      $.unwrap_expression,
      $.try_expression,
      $.paren_expression,
      $.struct_construction,
      $.anon_struct,
      $.struct_update,
      $.tuple_expression,
      $.list,
      $.typed_list,
      $.map_construction,
      $.string,
      $.triple_string,
      $.raw_string,
      $.tagged_type_string,
      $.tagged_type_triple_string,
      $.raw_tagged_string,
    )),
    type_identifier: $ => /[A-Z][a-zA-Z0-9_]*/,

    // Comments
    doc_comment: $ => token(prec(2, choice(
      '///',
      seq('///', /[^/\n].*/),
    ))),
    line_comment: $ => token(prec(1, choice(
      prec(3, /\/\/\/\/.*/),
      /\/\/[ \t]*/,
      seq('//', /[^>/\n].*/),
    ))),
  },
});

// The operators of a `binary_expression` over operand, each at its level,
// reading left to right. The levels are the Go parser's
// (internal/token/precedence.go), as are those of `is`, `as`, the ranges,
// `|>` and the prefix operators above; TestPrecedenceTablesMatch
// (internal/docscheck) holds every one of them to that table.
function binaryExpression(operand) {
  return choice(
    ...[
      ['+', 8], ['-', 8], ['*', 9], ['/', 9],
      ['|||', 8], ['^^^', 8], ['&&&', 9], ['<<<', 9], ['>>>', 9],
      ['==', 4], ['!=', 4], ['in', 4], ['<', 5], ['>', 5], ['<=', 5], ['>=', 5],
      ['and', 3], ['or', 2],
    ].map(([op, p]) => prec.left(p, seq(operand, op, operand))),
  );
}

function commaSep(rule) {
  return optional(commaSep1(rule));
}

function commaSep1(rule) {
  // Optional trailing comma: the formatter emits one on every multi-line
  // comma list (params, call args, struct/list/map literals, type args, …),
  // and the interpreter's parser accepts it, so the grammar must too.
  return seq(rule, repeat(seq(',', rule)), optional(','));
}

// The fields of a struct pattern, in either spelling: `x:, y: pat`, which may
// end in the rest, `..`, the fields the pattern does not name. With `alone`,
// the rest may also stand by itself, `Point{..}`. The rest is the `..` token,
// named `pattern_rest`.
function structPatternFields($, field, alone) {
  const rest = alias('..', $.pattern_rest);
  const fields = seq(field, repeat(seq(',', field)), optional(seq(',', rest)), optional(','));
  return alone ? choice(fields, seq(rest, optional(','))) : fields;
}

// The statements of a file. A statement ends at a line break
// (`_statement_end`) or a semicolon, so a second statement on a statement's
// line without one is an error (`x = 1 2`, `p = Point{}`). The Go parser
// refuses only the second form, a statement right after another with nothing
// between them; the formatter never writes two statements on one line. An item led by `//!`
// prompts (`decorated_item`) needs no separator before it: a prompt starts its
// line, and the scanner emits it where the line's statement end would be.
//
// Each separator ends the run of items before it rather than starting the
// item after it, so no item's subtree starts with an empty token: an editor
// asking for the node at an item's first column (Neovim's get_node) finds
// the item, not the zero-width separator.
function statements($, item = $._item) {
  const separator = repeat1(choice(';', $._statement_end));
  const run = seq(item, repeat($.decorated_item));
  return seq(
    repeat(';'),
    repeat(seq(run, separator)),
    optional(run),
  );
}

// The statements of a body below its header: the line break that ends the
// header, then statements as in `statements`. The scanner emits no
// `_statement_end` before a line that starts with `end` or `else`, which
// closes the body.
function bodyStatements($, item = $._item) {
  const separator = repeat1(choice(';', $._statement_end));
  const run = seq(item, repeat($.decorated_item));
  return seq(
    separator,
    optional(seq(run, repeat(seq(separator, run)), optional(separator))),
  );
}

// A type body: items one per line below the header, then `end`; `end` on
// the header's line when it has none. As in the Go parser, an item ends at
// a line break (`_statement_end`) or a semicolon, so a second item on an
// item's line without one is an error (`x: Int y: Int`). An item led by
// `//!` prompts (`decorated`) needs no separator before it: a prompt starts
// its line, and the scanner emits it where the line's statement end would
// be.
function typeBody($, item, decorated) {
  const separator = repeat1(choice(';', $._statement_end));
  const next = decorated
    ? choice(seq(separator, choice(item, decorated)), decorated)
    : seq(separator, item);
  // A `//!` prompt or a doc comment on the line after the header leaves no
  // statement end before a decorated first item.
  const first = decorated ? choice(seq(separator, choice(item, decorated)), decorated) : seq(separator, item);
  return choice(
    'end',
    seq(separator, 'end'),
    seq(first, repeat(next), optional(separator), 'end'),
  );
}

// A `case`'s or a binding `else`'s arms, one per line below its header,
// then `end`; `end` on the header's line when there are none.
function armsBody($, arm) {
  const separator = repeat1(choice(';', $._statement_end));
  return choice(
    'end',
    seq(separator, arm, repeat(seq(separator, arm)), optional(separator), 'end'),
  );
}

// The two forms of an `if` after its head (`if c`, or the condition-less
// pipe stage's `if`): the block form, `then` ending its line, each branch's
// statements below, an `else if c then` chain sharing one `end`; and the
// inline form, a value after `then` on its line, no `end`.
function ifForms($, head) {
  return choice(
    prec.right(seq(
      head,
      'then',
      field('consequence', $._expression),
      optional(seq($._same_line_else, 'else', field('alternative', $._expression))),
    )),
    seq(
      head,
      'then',
      optional(field('consequence', alias($._if_branch, $.block))),
      repeat(field('alternative', $.else_if_clause)),
      optional(field('alternative', $.else_clause)),
      'end',
    ),
  );
}
