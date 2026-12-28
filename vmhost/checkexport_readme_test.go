package vmhost

// The README TestCheckExport writes. The fields of the compiler's own structs
// are listed from their Go source, so the list is of what was written.

import (
	"fmt"
	"strings"
)

// readme is the export's README.md. Its text writes a backquote as two single
// quotes, since a Go raw string cannot hold one.
func (x *checkExporter) readme() string {
	var b strings.Builder
	b.WriteString(exReadme)
	section := func(title, text string) { fmt.Fprintf(&b, "\n## %s\n\n%s\n", title, text) }
	enums := map[string]bool{}
	s := x.schema
	tables := func(of string) {
		s.describe(&b, []string{of}, enums, func(field string) bool { return s.tabled[of+"."+field] })
	}
	section("The tables of declarations.jsonl", "What each table holds, from the compiler's source.")
	tables("analysis.FileDecls")
	section("The tables of elaboration.jsonl", "The fields of a ''Sites'' row are those of ''Symbol'' below.")
	tables("analysis.FileBodies")
	s.describe(&b, []string{"analysis.Symbol"}, enums, func(field string) bool {
		for _, name := range exSiteFields {
			if name == field {
				return true
			}
		}
		return false
	})
	section("The structs of the records and the image", "Each struct a row or a line of the image holds.")
	s.describe(&b, sortedKeys(s.noted), enums, nil)
	section("The nodes of tree.jsonl", "Each node type, and each part of one, with all its fields.")
	s.describe(&b, sortedKeys(s.nodeTypes), enums, func(field string) bool { return field != "Comments" && field != "Doc" })
	section("Enumerations", "The names the values of each type are written as.")
	for _, name := range sortedKeys(enums) {
		var values []string
		for _, v := range sortedInts(s.constants[name]) {
			values = append(values, "`"+s.constants[name][v]+"`")
		}
		fmt.Fprintf(&b, "- `%s`: %s\n", name[strings.Index(name, ".")+1:], strings.Join(values, ", "))
	}
	return strings.ReplaceAll(b.String(), "''", "`")
}

// exReadme is the part of the README written by hand.
const exReadme = `# The Nomi compiler's answers

Written by ''TestCheckExport'' (''vmhost/checkexport_test.go''). For each program
the Go compiler checks, this tree holds what the checker reported and
recorded, and what the IR builder made of it. A checker or a builder in
another language is right when it gives the same rows.

Two runs over one source tree write the same bytes. Nothing here depends on
the machine: this repository's directory is written ''<root>'', and a program's
own directory is left out.

## Layout

    index.json               counts, and every program with its directory
    prelude.jsonl            the names every file outside std starts with
    <population>/<program>/
      manifest.json          the program's files and counts
      diagnostics.jsonl      what the compiler reports, in order
      declarations.jsonl     what each file declares
      bodies.jsonl           what each name means and each expression's type
      elaboration.jsonl      what the checker records for the builder
      editor.jsonl           what an editor reads at places in the text
      given.jsonl            what each ''phrase'', ''noun'', ''embed'' and ''host fn'' stands for
      tree.jsonl             the checked syntax tree
      texts.jsonl            the text of each node a function shows
      effects.jsonl          the calls with an effect
      image.txt              the lowered functions
      src/                   the program's files, when it is not a file of the repository

The populations:

- ''std'': each module of the standard library, with its tests. The four files under
  ''std/_fixtures'', modules only a Go test's binary can have, are left out.
- ''files'': each tracked ''.nomi'' file outside ''std/'', as the entry of a program.
- ''embedded'': the programs the corpus holds as text inside a file.
- ''tour'', ''spec'': the site's and the spec's code blocks. A tour block's data
  files, packages and ''nomi.toml'' are under its ''src/'' too, where its
  embedded files are read.
- ''go'': the programs Go tests hold as strings. A string is one when it has no
  ''fmt'' hole, declares something, and parses or has a second line. The tests
  of the parser, the lexer and the formatter are left out. About 1,650 are not
  whole programs but text half typed, or what a command prints: the parser
  refuses them, and their ''manifest.json'' lists no files. The language server
  checks what the parser recovers of one, so it has an ''editor.jsonl''.

A program's files are its own and those it imports from outside std. Std's are
only under ''std''; its rows are named from everywhere else. ''elaboration'',
''tree'', ''effects'' and ''image.txt'' exist only for a program the front end
accepts (''"accepted": true''). ''image.txt'' needs one that lowers
(''"lowered": true''), and ''effects'' one outside std in which no literal was
refused either. A rejected program's ''declarations'' and ''bodies'' hold what
the checker knew when it stopped, for the files it reached.

A ''.jsonl'' file holds one JSON object a line. The order means something in
''diagnostics.jsonl'' and ''tree.jsonl'' only; every other file is sorted, so
compare it as a set of rows.

## Names of places

**A node's key** is the file, where the node is in the file's bytes, and its
type:

- ''main.nomi:0-96:FuncDef'': bytes 0 up to 96. Declarations and types have an end.
- ''main.nomi:22:Call'': every other node has a start only.
- ''main.nomi:22:Call#2'': the second node with that place and type, in the
  order a walk from the root meets them.
- ''main.nomi:499:Block/0/2:IntLit'': a node no text wrote, by the child numbers
  from the nearest written one above it (0 is the first child).
- ''main.nomi:~impl Equatable for P/2:FuncDef'': the same, under a declaration the
  checker made, which is named by what it declares.
- ''main.nomi:22:Call.SubtypeLiterals:Call'': a tree that only the record or the
  field named after the dot holds. ''/'' numbers go on from there.

''tree.jsonl'' holds every node with its key, so a reader can take keys from it
instead of working them out.

**A position** is ''<file>:<start>-<end>'', in bytes, where the end is that of the
name that starts there (equal to the start when no name does). One the checker
made up is the key of the node that holds it, with ''.Name'' after it when it is
the node's ''NameLine'' and ''NameCol'', and ''.Params.0'' when a part of the node
holds it. A file alone is a position with no line. ''<file>:?<line>:<col>'' is a
position no byte or node has.

**What a name means** is ''{"kind", "name", "at"}'': the symbol's kind, its name
where it is declared, and that position. A module's ''at'' is its file. A field's
is often ''?:<line>:<col>'', since the checker's symbol does not say the file. A
built-in has no ''at''.

In ''diagnostics.jsonl'', and in the fields of a tree node, lines and columns count
from 1, a column counts bytes, and an end is one past the last byte.

## Types

    type    = named | "dyn " named | func | tuple | record | param | "?" | "_"
            | "List<" type ">" | "Map<" type ", " type ">"
            | "(" bounds ")" | "partial<" type ">"
            | "alias " name "<" params "> = " type
    named   = [origin "::"] name ["<" type {", " type} ">"]
    func    = "fn" ["[" defaults "]"] "(" [type {", " type}] ") -> " type
              [" where {" param ": " bounds {", " param ": " bounds} "}"]
    bounds  = "dyn " named {" + dyn " named}
    tuple   = "(" type ", " type {", " type} ")"
    record  = "{" name ": " type {", " name ": " type} "}"
    param   = "'" name

''origin'' is the module that declares the type (''std/option''); a type of the
language has none (''Int''). ''dyn'' marks an interface. A generic type with no
arguments is the declaration itself. ''[n]'' is how many parameters have defaults.
''?'' is a type the checker left open, and ''_'' is no type. An inferred type that
was solved is written as its solution. ''(A + B)'' is a value of every interface
named.

## diagnostics.jsonl

''phase'' says which step reported it: ''check'' (the front end; the program is
rejected), ''lower'', ''literal'' (a literal that breaks its subtype's rule),
''effect'', ''warning'' and ''advice''. ''severity'' is ''error'', ''warning'' or ''hint''.
Then ''code'' (empty for a diagnostic with none), ''file'', ''line'', ''col'',
''end_line'', ''end_col'', ''message'', and where there are any ''args'', ''hints'',
''related'' (places with a message) and ''fix'' (''title'', ''file'' when it is another
file, ''edits'', ''markers'', and ''rename'' for one an editor applies as a rename).
A step after an error does not run.

## declarations.jsonl

- ''"row":"name"'': a name in a file's module scope: ''file'', ''name'', ''means'',
  ''visibility'', ''type''. The names the prelude gives every file outside std are
  in ''prelude.jsonl'' instead.
- ''"row":"function"'': a function or a member of an interface or impl: ''at'',
  ''name'', ''visibility'', ''of'' (the type or interface whose body declares it),
  ''interface'', ''implements'', ''params'' (names), ''type'', and ''type_params'', each
  with its bounds.
- ''"row":"type"'': a struct, enum, type, subtype, alias or interface. ''definition''
  is its structure: fields, variants, members, the subtype's rule and base. A
  field's own type is written as text.
- ''"row":"once"'': a module-level value.
- ''"row":"program"'': on the entry file, what ''boot'' gives the program: the app
  fields' types, the boot functions, and the files with functions that need them.
- ''"table":"<name>"'': an entry of a table below: ''at'' is its key, when it has
  one, and ''value'' what it holds.

An impl is an ''ImplBlock'' in ''tree.jsonl''; what it answers is in the tables. An
effect is no part of a signature: see ''effects.jsonl''.

A record writes a struct as an object of its fields that are not zero, by their
Go names: one that is missing is false, 0, empty or the first of its
enumeration's names. A node, a position, a type and a symbol inside one are written as
above, and an enumeration as its constant's name. A list of ''Recording'' is a set.

## bodies.jsonl

- ''"row":"def"'': a name a declaration, parameter, pattern or binding defines:
  ''at'', ''kind'', ''name'', ''type''.
- ''"row":"ref"'': a use of a name: ''at'', ''means'', and the type it has there.
- ''"row":"expr"'': an expression, by its node's key, and its type.

What the prelude's imports define is left out, and so are the symbols the
checker keeps for an editor's hover on a keyword or a literal.

## editor.jsonl

- ''"row":"at"'': the start of a token, of at most 24 a file at equal steps.
  ''at'' is ''<file>:<start>''. ''names'' is what the scopes around it define, but for
  the module's own, each as ''<name>@<start>''; one name a scope defines twice is
  the last, and one it defines after the place is there too. ''means'' is the
  name at the place, as in ''bodies.jsonl'', with ''written'', a local's type as the
  file would write it. ''shows'' takes its place where the checker keeps a hover
  for a keyword or a literal, and is its kind.
- ''"row":"pun"'': the label of a field or an argument written without its value
  (''{size:}''). ''label'' is what the label names and ''type'' its type; what the
  value names is a ''ref'' row.
- ''"row":"error"'': what the language server reports in a file with syntax errors,
  beside those: ''line'', ''col'', ''message''.

## elaboration.jsonl

Each row is an entry of a table the checker fills for the builder, as in
''declarations.jsonl''. ''Sites'' is not one table of the compiler's: it holds, by
position, the fields of a reference's symbol that say what was decided at that
use, beside what the name means.

A table the compiler keys by node can hold a node it tried and dropped, which no
tree or record holds and nothing can look up. Those have no row; ''index.json''
counts them as ''unplaced'', with the few positions written ''?<line>:<col>''.

### What the builder asks that no row answers

The builder also calls the checker's functions, which work out an answer from the
rows here and in ''declarations.jsonl'': which impl serves a type
(''ImplBlockServesAt'', ''ImplBlockArgsAt'', ''BestImplPrecedence''), what a use
elaborates to (''Elaborate'', ''CalleeAt'', ''OperatorUseAt'', ''DisplayAt'',
''SubtypeReadAt''), whether a type fits another (''TypesEqual'', ''TypeAssignable''), the
shape of a subtype (''SubtypeShape'', ''SubtypeBase'', ''SubtypeChecks''), and whether a
block always leaves (''AlwaysExits''). A builder needs its own of each. What a file
embeds is read from disk.

## tree.jsonl

One row a declaration: the written ones in order, then the ones the checker made
(derived impls, a subtype's functions), then the trees only a record holds. A
node is ''{"node": <type>, "at": <key>, ...}'' with its fields that are not zero,
by their Go names. Two parents can hold one node (a derived impl shares the types
its declaration wrote), which is then written under both, the same. A part that
is no node is an object of its fields, with ''part''
when it can be one of several. A node that is held elsewhere is its key alone.
Comments and doc text are left out. ''Line'' and ''Col'' are left out where the key
gives them, and for a node no text wrote. A written node under one no text
wrote, such as the body of ''fn n -> n + 1'', has a key that counts children, so
''text'' says where it is in the file, as a key would: ''start-end'', or ''start''.

## texts.jsonl

A row for each node whose text the builder writes into a function, by the node's
key, as ''nomi fmt'' lays it out: the operand of a ''dbg'', a ''try'', each stage of a
pipe, a pipe that ends in a ''try'', the parts of an assertion, the value of a
binding, a table of subtests, a typed literal, what a test's blocks end in and
its setup. The row of a ''must'' has ''must'' in place of ''text'': what a failure
shows of its operand. A literal in triple quotes that an assertion compares has
''before'' and ''after'': the assertion's text around it, since the report leaves the
literal out. What a ''phrase'', a ''noun'' or an ''embed'' declares has ''made'', the
keyword: the name and the table of the first two, the table of a phrase with the
types of its parameters and ''arguments'' with the function of ''std/phrase'' that takes
each, and of an ''embed'' its files and the directories it names that do not exist.
A ''host fn'' of the
program has ''host'': why its signature cannot cross as JSON, or nothing. The body of a
test has ''cases'': the name a report gives it, its group's clock when that is ''Virtual'', and the
key, the line and the text of the ''boot'' its group calls. There is one for each row
of the group's table.

## effects.jsonl

A row for each call with an effect that a check walks to, from ''main'' and from
the tests (''tests''). The checker holds no effects: this walk runs over the
lowered functions. ''Name'' is the effect, ''Callee'' the function that has it, ''Site''
the call, and ''Chain'' the functions between.

## image.txt

The functions of the program's own modules, and the copies it made of std's
generic functions; under ''std'', that module's functions. Compare it a function at
a time, by linkage name. The numbers are given in the order of one walk, so
they do not depend on the order a builder makes things in.

    module "<name>"
      <a line for each boot, cell, test and dispatch row, sorted>
    func <name> "<source name>" (<parameters>) in <file> @<position>
      impl type=... interface=... func=...
      b0 "<label>" [fault=b2 @<position>] @<position>
        mark <kind> @<position>
        <Instruction> <field>=<value> ... @<position>
      var Name=... Temp=... Type=... Scope=... Decl=...
      pipe ...
      type t1 <type>

- Functions are sorted by name. A linkage name is ''@"..."''. A function with none
  is ''<the one around it>/<n>'', numbered as the walk meets them, and follows it;
  a test's is ''test/<n>''.
- Blocks are numbered from the first, depth first: a block, then what its
  terminator goes to in the order the terminator lists them, then its fault
  block. Blocks nothing goes to come last.
- Temporaries ''t1'', ''t2'' are numbered as the text first names them: the
  parameters, then each block's instructions. ''_'' is none. ''type'' gives each one's
  type.
- A local is ''%"name".<n>'', the n-th of that name the function binds, in the
  order of the blocks. ''^'' before it means the function around binds it, and
  ''^^'' the one around that.
- A deferred call's ''id'' counts from 1 in the same way.
- An instruction is its Go type's name, then its fields that are not zero, in
  the order of its struct. A list is ''[a b]'', a part is ''{a=1 b=2}'', an
  enumeration is its constant's name (written even when zero).
- ''mark'' is where a statement starts, for a debugger. ''var'' is a debugger's
  variable and ''pipe'' a pipeline stage's.
- A position is ''@line:col-line:col'' of what it covers, with ''~'' after it when the
  checker made it, and the file in parentheses when it is not the function's.
  ''@_'' is none.
- ''dispatch'' rows say which function a method of an interface reaches at a type;
  ''display'', ''row_debug'', ''equates'' and ''hashes'' which one the runtime calls;
  ''unretained'' the impls no program can reach.
- After the modules come the values a load checks or a host uses: ''literal'',
  ''subtype'', ''subtype_rule'', ''export'', ''host_fn'' and ''host_key'' lines. Then a ''layout'' line for
  each struct and enum type the text names: its fields or variants, in order.
`
