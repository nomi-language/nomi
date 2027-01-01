;; An import that a function asks, the ways a call fails, and a memory that
;; the module does not export.
(module
  (import "env" "ask" (func $ask (param i32) (result i32)))
  (memory 1 3)

  (func (export "go") (param i32) (result i32)
    local.get 0
    call $ask
    i32.const 1
    i32.add)
  (func (export "dies")
    unreachable)
  (func (export "load") (param i32) (result i32)
    local.get 0
    i32.load)
  (func (export "grow") (param i32) (result i32)
    local.get 0
    memory.grow)
  (func (export "grow_and_die") (param i32)
    local.get 0
    memory.grow
    drop
    unreachable)
  (func $deep (export "deep")
    call $deep))
