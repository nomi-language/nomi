;; A start function, which the module exports, that asks an import.
(module
  (import "env" "ask" (func $ask (param i32) (result i32)))
  (func $first (export "first")
    i32.const 3
    call $ask
    drop)
  (start $first))
