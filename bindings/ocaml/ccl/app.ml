(* Ccl.App: CCL's C ABI for OCaml.  The core: the app, components as (app, id) pairs, properties by
   path, methods by name, events and their arguments.  The typed modules (Ccl.Button, Ccl.Edit ...)
   are generated over it by ccl-bindgen; the C stubs are ccl_stubs.c.

   Every call must run on the thread that made the app.  A failing call raises [Error (code, message)]. *)

(** CCL refused: the status ([CCL_E_*], negative) and CCL's message. *)
exception Error of int * string

let () =
  Callback.register "ccl.error" (fun (code : int) (msg : string) -> raise (Error (code, msg)));
  Printexc.register_printer (function
    | Error (code, msg) -> Some (Printf.sprintf "Ccl.App.Error(%d, %S)" code msg)
    | _ -> None)

(** The app: the [CclApp] pointer. *)
type t = int

(** A component: the app and its id ([-1] is none). *)
type component = { app : t; id : int }

(** The arguments of an event ([CclArgs]); valid only while the handler runs. *)
type args = { args_app : t; ptr : int }

(** What a handler gets: the component the event is in and its arguments. *)
type event = { sender : component; args : args }

(** A value of a method call, a result or an event field. *)
type value =
  | Nil
  | Bool of bool
  | Int of int
  | Float of float
  | Str of string
  | Color of int  (** 0xRRGGBB *)
  | Ref of int  (** a component id, [-1]: none *)
  | List of string list
  | Rect of int * int * int * int  (** left, top, right, bottom *)
  | Point of int * int

external app_new : int -> string -> t = "ccl_ml_app_new"
external app_free : t -> unit = "ccl_ml_app_free"
external material_dark_raw : t -> bool -> unit = "ccl_ml_material_dark"
external last_error : unit -> string = "ccl_ml_last_error"
external load_warnings : t -> string = "ccl_ml_load_warnings"
external register_class : t -> string -> unit = "ccl_ml_register_class"
external register_all : t -> unit = "ccl_ml_register_all"
external load_form_id : t -> string -> int = "ccl_ml_load_form"
external find_id : t -> int -> string -> int = "ccl_ml_find"
external main_form_id : t -> int = "ccl_ml_main_form"
external form_of_id : t -> int -> int = "ccl_ml_form_of"
external component_name : t -> int -> string = "ccl_ml_component_name"
external component_class : t -> int -> string = "ccl_ml_component_class"
external get_str_raw : t -> int -> string -> string = "ccl_ml_get_str"
external get_int_raw : t -> int -> string -> int = "ccl_ml_get_int"
external get_bool_raw : t -> int -> string -> bool = "ccl_ml_get_bool"
external set_str_raw : t -> int -> string -> string -> unit = "ccl_ml_set_str"
external set_int_raw : t -> int -> string -> int -> unit = "ccl_ml_set_int"
external set_bool_raw : t -> int -> string -> bool -> unit = "ccl_ml_set_bool"
external prop_kind_raw : t -> int -> string -> int = "ccl_ml_prop_kind"
external prop_list_raw : t -> int -> string = "ccl_ml_prop_list"
external method_list_raw : t -> int -> string = "ccl_ml_method_list"
external call_raw : t -> int -> string -> value array -> value = "ccl_ml_call"
external canvas_call_raw : int -> string -> value array -> value = "ccl_ml_canvas_call"
external bind_event_raw : t -> int -> string -> (int -> int -> int -> unit) -> unit = "ccl_ml_bind_event"
external register_method_raw : t -> string -> (int -> int -> int -> unit) -> unit = "ccl_ml_register_method"
external args_kind_raw : int -> int = "ccl_ml_args_kind"
external args_type_raw : int -> string = "ccl_ml_args_type"
external args_fields_raw : int -> string = "ccl_ml_args_fields"
external args_get_raw : int -> string -> value = "ccl_ml_args_get"
external args_set_raw : int -> string -> value -> unit = "ccl_ml_args_set"
external show_form_raw : t -> int -> unit = "ccl_ml_show_form"
external hide_form_raw : t -> int -> unit = "ccl_ml_hide_form"
external show_modal_raw : t -> int -> int = "ccl_ml_show_modal"
external run : t -> unit = "ccl_ml_run"
external terminate : t -> unit = "ccl_ml_terminate"
external process_messages : t -> unit = "ccl_ml_process_messages"
external sync : t -> unit = "ccl_ml_sync"
external pump_raw : t -> int -> unit = "ccl_ml_pump"
external click_raw : t -> int -> unit = "ccl_ml_click"
external show_message : t -> string -> unit = "ccl_ml_show_message"
external message_dlg_raw : t -> string -> string -> int -> int -> int = "ccl_ml_message_dlg"

(* ---- the app ---- *)

(** Makes an app.  [full]: every feature CCL has ([CCL_APP_FULL]); [widgetset]: another widgetset than the platform's. *)
let create ?(full = false) ?(widgetset = "") () : t = app_new (if full then 1 else 0) widgetset

(** Frees the app (not inside an event handler). *)
let free = app_free

(** Switches the Material look between light and dark (the Skia widgetset in a runtime built with the material controls). *)
let set_material_dark = material_dark_raw

let none = -1

(** [run app] shows the main form and runs until the last form closes. *)
let run = run

let pump (app : t) n = pump_raw app n

(* ---- components ---- *)

let component app id = { app; id }

(** The form [form] was loaded as. *)
let load_form app text : component = { app; id = load_form_id app text }

let main_form app : component option =
  match main_form_id app with
  | -1 -> None
  | id -> Some { app; id }

(** The component named [name] in [owner]; raises [Error] when there is none. *)
let find (owner : component) name : component =
  match find_id owner.app owner.id name with
  | -1 -> raise (Error (-2, Printf.sprintf "%s has no component %s" (component_name owner.app owner.id) name))
  | id -> { app = owner.app; id }

let find_opt owner name = try Some (find owner name) with Error _ -> None
let name (c : component) = component_name c.app c.id
let class_name (c : component) = component_class c.app c.id

(** The form a component is on (the component itself when it is a form, or is on none). *)
let form_of (c : component) : component =
  match form_of_id c.app c.id with
  | -1 -> c
  | id -> { app = c.app; id }

(* ---- properties, by path ("Caption", "Font.Size", "Panels[1].Text") ---- *)

let get_str (c : component) path = get_str_raw c.app c.id path
let get_int (c : component) path = get_int_raw c.app c.id path
let get_bool (c : component) path = get_bool_raw c.app c.id path
let get_float (c : component) path = float_of_string (get_str c path)
let set_str (c : component) path v = set_str_raw c.app c.id path v
let set_int (c : component) path v = set_int_raw c.app c.id path v
let set_bool (c : component) path v = set_bool_raw c.app c.id path v
let set_float (c : component) path (v : float) = set_str c path (Printf.sprintf "%.17g" v)

(** The kind of a property ([CCL_KIND_*]). *)
let prop_kind (c : component) path = prop_kind_raw c.app c.id path

(** The names of the properties ("Name:Kind" lines). *)
let prop_list (c : component) = prop_list_raw c.app c.id

(** The methods ("Name(p: Kind): Kind" lines). *)
let method_list (c : component) = method_list_raw c.app c.id

(** Calls a method by name. *)
let call (c : component) meth (args : value list) : value = call_raw c.app c.id meth (Array.of_list args)

(* ---- events ---- *)

let guard what (h : event -> unit) app sender args =
  let ev = { sender = { app; id = sender }; args = { args_app = app; ptr = args } } in
  try h ev
  with e ->
    (* Nothing may unwind into CCL: report it and go on. *)
    Printf.eprintf "ccl: exception in %s: %s\n%!" what (Printexc.to_string e)

(** Binds [handler] to the event [event] ("OnClick") of a component. *)
let bind (c : component) event (handler : event -> unit) = bind_event_raw c.app c.id event (guard event handler)

(** Registers [handler] as the method [name] forms name in their events ("OnClick = Button1Click"); before the form loads. *)
let register_method (app : t) name (handler : event -> unit) = register_method_raw app name (guard name handler)

(* ---- event arguments ---- *)

let args_type (a : args) = args_type_raw a.ptr
let args_fields (a : args) = args_fields_raw a.ptr
let args_kind (a : args) = args_kind_raw a.ptr
let args_get (a : args) field = args_get_raw a.ptr field
let args_set (a : args) field v = args_set_raw a.ptr field v

(* ---- running ---- *)

let show_form (c : component) = show_form_raw c.app c.id
let hide_form (c : component) = hide_form_raw c.app c.id

(** Shows the form modally; the modal result ([CCL_MR_*]). *)
let show_modal (c : component) = show_modal_raw c.app c.id

(** Clicks a button as the user would. *)
let click (c : component) = click_raw c.app c.id
