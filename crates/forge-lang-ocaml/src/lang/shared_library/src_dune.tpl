; The OCaml code, without any C: ordinary library, tested by tests/.
(library
 (name $ID_logic)
 (wrapped false)
 (modules logic))

; The shared library: the OCaml runtime, the code above, exports.ml (which registers it
; with Callback.register) and stubs.c (the C functions that call those callbacks).
; (modes shared_object) makes exports.so (exports.dll on Windows).
(executable
 (name exports)
 (modules exports)
 (libraries $ID_logic)
 (modes shared_object)
 (foreign_stubs
  (language c)
  (names stubs)
  (extra_deps ../include/$ID.h)
  (flags
   (:standard -I %{project_root}/include -fvisibility=hidden))))
