;; An import of nothing called twice by one function, and once before a
;; trap by another. state.wasm is this module as
;; internal/stdwasm/fixtures_test.go assembles it.
(module
  (import "env" "tick" (func $tick))

  (func (export "tick_twice")
    call $tick
    call $tick)
  (func (export "tick_then_trap")
    call $tick
    unreachable))
