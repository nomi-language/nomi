;; An `_initialize` that calls its import. initialize.wasm is this module
;; as internal/stdwasm/fixtures_test.go assembles it.
(module
  (import "env" "tick" (func $tick))

  (func (export "_initialize")
    call $tick))
