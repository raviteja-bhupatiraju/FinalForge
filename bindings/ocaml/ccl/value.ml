(* Ccl.Value: the values of method calls, results and event fields. *)

type t = App.value =
  | Nil
  | Bool of bool
  | Int of int
  | Float of float
  | Str of string
  | Color of int
  | Ref of int
  | List of string list
  | Rect of int * int * int * int
  | Point of int * int

exception Type_error of string

let fail what (v : t) =
  let k = match v with
    | Nil -> "nil" | Bool _ -> "bool" | Int _ -> "int" | Float _ -> "float" | Str _ -> "string"
    | Color _ -> "color" | Ref _ -> "component" | List _ -> "list" | Rect _ -> "rect" | Point _ -> "point" in
  raise (Type_error (Printf.sprintf "expected %s, got %s" what k))

let to_unit (_ : t) = ()
let to_bool = function Bool b -> b | Int i -> i <> 0 | v -> fail "bool" v
let to_int = function Int i | Color i -> i | Bool b -> if b then 1 else 0 | Float f -> int_of_float f | v -> fail "int" v
let to_float = function Float f -> f | Int i -> float_of_int i | v -> fail "float" v
let to_string = function Str s -> s | v -> fail "string" v
let to_color = function Color i | Int i -> i | v -> fail "color" v
let to_list = function List l -> l | Nil -> [] | v -> fail "list" v
let to_rect = function Rect (l, t, r, b) -> (l, t, r, b) | v -> fail "rect" v
let to_point = function Point (x, y) -> (x, y) | v -> fail "point" v

(** A component result: the component in [app], [None] for nil. *)
let to_component (app : App.t) = function
  | Ref (-1) | Nil -> None
  | Ref id -> Some { App.app; id }
  | v -> fail "component" v

let of_component (c : App.component) = Ref c.id
