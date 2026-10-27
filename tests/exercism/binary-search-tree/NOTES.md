# Binary Search Tree

Subject: Collections & Algorithms

Insert values into a binary search tree, check the shape it builds, and read its values back in sorted order.

Adapted from Exercism problem-specifications (MIT), exercises/binary-search-tree.

## Choices

- The tree is a generic enum, `Tree<T>`: a `Leaf`, or a `Node` with named `left`, `value` and `right` fields. It is a value, so `insert` answers a new tree that shares the subtrees it did not change.
- `insert` is a `case` with a guard: an empty tree becomes a node, a value at most the node's goes left (`when value <= here`), and anything else goes right. That puts an equal value on the left, as the canonical "same number at left node" case asks.
- `from` builds a tree by `Iter.reduce` over the values from an empty tree, and `sorted` reads it in order, left subtree, value, right subtree.
- The functions are generic over any `T: Comparable`. The canonical data writes the values as strings (`"4"`), to stay out of each language's number types; the tests use `Int`s, which is what the strings stand for.
- `derive Equatable for Tree<T>` lets the shape cases compare the built tree with the expected one, written as nested `#.Node{...}` literals.
- The functions are file-level, `binary_search_tree.insert(tree, 5)`, rather than in `impl Tree<T>`, because a generic owner function of a generic type cannot be called from another file yet (circular-buffer's friction).
- The two canonical properties are two `subtests` tables. The shape table is annotated `List<#(String, List<Int>, Tree<Int>)>` so each `#.Node{...}` is a `Tree<Int>`.

## Friction

- [bug] A bare variant without a payload of a generic enum does not run: `t: Tree<Int> = .Leaf` checks, but `nomi test` reports it as not supported yet, as a field (`#.Node{left: .Leaf, ...}`) or anywhere else a `Tree<T>` is expected. The qualified `Tree.Leaf` runs, as does `.Leaf` of an enum that is not generic and `.Leaf` in a pattern, so the trees here write `Tree.Leaf`.
