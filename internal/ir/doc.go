// Package ir is the representation between the checked Nomi AST, as
// `internal/irbuild` builds it, and its consumer, the VM (`internal/vm`), which
// compiles each Func to bytecode.
//
// Three decisions are load-bearing in ir.go and the files beside it:
//
//  1. An operation that can fault records that a fault is possible at this
//     point, and where the point is. It does not record how the fault is
//     delivered: rt carries the error and the VM delivers it. Int arithmetic
//     is exact at any size, so only a zero divisor faults it. See arith.go.
//
//  2. Position is mandatory and per node. Nothing in this package inherits
//     a position: every constructor takes one as its first parameter, every
//     field holding one is unexported, and Block.Append and Block.SetTerm
//     reject a node whose position is invalid.
//
//  3. An assertion's rendered source text is a field on the node:
//     `Assert.Text`, `Record.Text` and `Try.Text`. `?` carries one because
//     whoever reports a non-local exit prints where it left from. The
//     renderer is one function (`format.RenderNode`); which node to render is
//     the producer's choice, and it is recorded here. See assert.go and
//     try.go.
//
// Shape: linear with explicit temporaries, basic blocks and terminators, not a
// tree. Blocks and terminators are here because a Nomi right operand can
// need statements, so short-circuit `and` / `or` cannot be an expression
// tree: each is a Branch, a block for the right operand and a Copy into one
// destination, which BeginShortCircuit builds. See logic.go.
//
// Not SSA: a temporary may be assigned by more than one instruction, because
// the two arms of a branch write one destination. Copy exists for exactly
// that.
//
// A call in tail position says so: the front end decides tail position,
// `Call.Tail()` records it, and [TailTransfers] answers which of those calls
// the VM runs by replacing the activation (tail.go).
//
// The type and declaration table (table.go) is what an operation's operands
// and callee are named in.
//
// [Symbol] (ir.go) is what the table replaces where a signature is needed;
// it remains the right shape wherever a name plus an identity is all an
// operand has, which includes a pattern's own bindings (destructure.go).
//
// # Updates written in place
//
// A Nomi update makes a new value, so a consumer may write an update into
// its base, or a collection operation into its operand, only when nothing
// can read the old value again. [Owns] answers that from the graph and
// what the function's direct callees return, as [TailTransfers] answers
// which tail calls transfer. Per alias class (the temporaries Copy, Bind
// and a parameter's RefLocal join) it answers never, or a need: a mask of
// the parameters whose arguments the caller must have handed over, and
// of those it must have handed over deep (bit [DeepBit]+j), for the class
// to be owned. A class is owned when every write is a literal, an update,
// a fresh collection, a parameter, an owned callee result, an owned
// collection operation, a granted field read or a fold that hands its
// accumulator on, and every read is a move within the class, a field
// read, a variant test, a borrowing lookup, a Return, or a read after
// which no member is live (a move: whoever receives it is its one holder).
// It is owned DEEP when the values its fields hold are its own too; a
// field read of a class owned deep (a Some's or an Ok's payload among
// them) owns the value it reads when nothing reads that field through the
// class again (fields.go). A collection operation that answers a Maybe
// (`Vector.set`) answers it owned deep, so `Vector.set(v, i, x)!` hands
// the vector on owned. From that it answers the updates
// and collection operations that may write in place, the arguments each
// direct call hands on, the folds (`Iter.reduce`, `Iter.map_reduce`) that
// may hand their callback the accumulator ([Fold]), and the function's
// own [ResultOwnership], which its callers' analyses and its folds read
// through [Callees]. [InPlaceUpdates] is the part that needs no caller and
// no callee. unique.go's and fields.go's file comments have the rules. The
// VM is the consumer
// (internal/vm package doc, "Updates written in place"). The fact is not
// stored, so it cannot go stale and no image carries it.
//
// # Objects
//
// A symbol another module can name carries a linkage name (Symbol.Link),
// which internal/irbuild builds from the declaration (internal/irbuild
// package doc, "Linkage names"). The image codec writes it, so a module
// encoded alone ([EncodeObject]) is an object: a [Linker] resolves every
// linkage name to one symbol across the objects it decodes, linking a name
// two objects define once when the bodies encode identically, and hands
// the VM ordinary modules. [CheckLinkage] reports a symbol two modules name
// with no linkage name, and two symbols sharing one with different code.
// [Parts] encodes each function and cell of a module on its own, so two
// lowerings of one module compare part by part. link.go's file comment
// has the rules. TestLink_* hold the linker's rules, and
// internal/expectation's TestObjectsLinkToTheSameProgram runs every
// recorded program linked through objects.
package ir
