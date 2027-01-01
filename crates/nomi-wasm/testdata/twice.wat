;; A function that answers what its import does. twice.wasm is this module,
;; assembled.
(module
  (import "env" "twice" (func $twice (param i64) (result i64)))

  (func (export "twice") (param i64) (result i64)
    local.get 0
    call $twice))
