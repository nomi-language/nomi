;; An `_initialize` that calls its import. initialize.wasm is this module,
;; assembled.
(module
  (import "env" "tick" (func $tick))

  (func (export "_initialize")
    call $tick))
