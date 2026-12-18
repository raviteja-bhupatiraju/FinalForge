(* Ccl.Component: the untyped component, as the typed classes use it. *)

type t = App.component = { app : App.t; id : int }

let find = App.find
let find_opt = App.find_opt
let name = App.name
let class_name = App.class_name
let form_of = App.form_of
let get_str = App.get_str
let get_int = App.get_int
let get_bool = App.get_bool
let get_float = App.get_float
let set_str = App.set_str
let set_int = App.set_int
let set_bool = App.set_bool
let set_float = App.set_float
let call = App.call
let bind = App.bind
let prop_list = App.prop_list
let method_list = App.method_list
let show = App.show_form
let hide = App.hide_form
let show_modal = App.show_modal
let click = App.click

(** The component called [name] on the form of [c], found by walking down from the form. *)
let on_form (c : t) name = find (form_of c) name
