; Functions
(function_definition
  "fn" @context
  name: (identifier) @name) @item

(function_definition
  "fn" @context
  name: (type_identifier) @name) @item

; Keyword declarations (`phrase cart_items`)
(keyword_declaration
  keyword: (identifier) @context
  name: (identifier) @name) @item

; Structs
(struct_definition
  "struct" @context
  name: (qualified_type_identifier) @name) @item

; Enums
(enum_definition
  "enum" @context
  name: (qualified_type_identifier) @name) @item

; Enum variants (children of enum_definition)
(enum_variant
  name: (type_identifier) @name) @item

; Interfaces
(interface_definition
  "interface" @context
  name: (type_identifier) @name) @item

; Tests
(test_declaration
  "test" @context
  name: (_) @name) @item
(group_declaration
  "group" @context
  name: (_) @name) @item
(group_subtests
  "subtests" @context
  rows: (_) @name) @item

; Interface methods (children of interfaces)
(interface_method
  name: (identifier) @name) @item

(interface_method
  name: (type_identifier) @name) @item

; Type definitions
(type_definition
  ["type" "subtype"] @context
  name: (qualified_type_identifier) @name) @item

; Type aliases
(type_alias
  "typealias" @context
  name: (qualified_type_identifier) @name) @item

; Once bindings (the only "set once, never changes" declaration)
(once_binding
  "once" @context
  name: (identifier) @name) @item

(once_binding
  "once" @context
  name: (type_identifier) @name) @item

; Host functions
(extern_func_definition
  (host_keyword) @context
  name: (identifier) @name) @item

(extern_func_definition
  (host_keyword) @context
  name: (type_identifier) @name) @item

; Host types
(extern_type_definition
  (host_keyword) @context
  name: (qualified_type_identifier) @name) @item

(derive_conformance
  interface: (_) @name) @item

; An interface's own functions (`impl Iface`, its functions below, `end`).
; A type's own functions are in its body, so they list under the type.
(impl_block
  !interface
  "impl" @context
  receiver: (_) @name) @item

; Impl blocks (`impl Iface for Type`) implementing an interface for a
; type; the interface names the block, the implementing type is its context.
(impl_block
  interface: (_) @name
  "for" @context
  receiver: (_) @context) @item
