(* Polymorphic variants: variants without a type declaration.

   An ordinary variant ([type t = A | B]) belongs to ONE type; you must declare
   it first, and constructors of different types cannot be mixed.  A
   polymorphic variant is written with a backtick, [`Shipped], and needs no
   declaration.  Types describe sets of tags: [ `A | `B ] means exactly these,
   [> `A ] means at least this one, [< `A | `B ] means at most these.

   That makes them ideal for two jobs, both shown here:
   1. status types you can split, reuse and extend
   2. error types that grow automatically as you chain functions *)

(* ---- 1. Status types built from pieces -------------------------------- *)

type waiting = [ `Ordered | `Packed ]
type moving = [ `Shipped of string | `Out_for_delivery ]
type finished = [ `Delivered | `Returned of string | `Cancelled ]

(* A new type that is the union of the three.  [| ...] splices tags in. *)
type status = [ waiting | moving | finished ]

let describe : status -> string = function
  | `Ordered -> "order received"
  | `Packed -> "packed at the Harbor Foods warehouse"
  | `Shipped carrier -> "handed to " ^ carrier
  | `Out_for_delivery -> "out for delivery"
  | `Delivered -> "delivered"
  | `Returned why -> "returned: " ^ why
  | `Cancelled -> "cancelled"

(* A function on just one piece.  The compiler knows [finished] statuses can
   never go anywhere, so there is no [next] for them. *)
let next_after_waiting : waiting -> status = function
  | `Ordered -> `Packed
  | `Packed -> `Shipped "Bay Freight"

(* [#finished] in a pattern means "any of the tags in the type finished". *)
let is_final : status -> bool = function
  | #finished -> true
  | #waiting | #moving -> false

let advance : status -> status = function
  | #waiting as w -> next_after_waiting w
  | `Shipped _ -> `Out_for_delivery
  | `Out_for_delivery -> `Delivered
  | #finished as f -> f

(* Extending a type later, without touching the old code.  [describe_ext]
   handles the new tag and hands everything else to [describe]. *)
type extended = [ status | `On_hold of string ]

let describe_ext : extended -> string = function
  | `On_hold why -> "on hold: " ^ why
  | #status as s -> describe s

(* The reverse direction: a value that is already a [status] is also an
   [extended]; the [:>] operator says so explicitly. *)
let widen (s : status) : extended = (s :> extended)

(* The journey of a parcel, as a list we can print. *)
let journey start =
  let rec go s acc =
    if is_final s then List.rev (s :: acc) else go (advance s) (s :: acc)
  in
  go start []

(* ---- 2. Errors that grow ---------------------------------------------- *)

type order = { id : int; paid : bool; address : string option; weight_g : int }

let orders =
  [
    { id = 1; paid = true; address = Some "12 Dock Street"; weight_g = 900 };
    { id = 2; paid = false; address = Some "5 Quay Lane"; weight_g = 400 };
    { id = 3; paid = true; address = None; weight_g = 250 };
    { id = 4; paid = true; address = Some "9 Mill Road"; weight_g = 40_000 };
  ]

(* Each function lists only ITS OWN errors, with an open type [> ...]. *)
let find_order id =
  match List.find_opt (fun o -> o.id = id) orders with
  | Some o -> Ok o
  | None -> Error (`No_such_order id)

let check_paid o = if o.paid then Ok o else Error (`Unpaid o.id)

let check_address o =
  match o.address with Some a -> Ok (o, a) | None -> Error `Address_missing

let check_weight (o, a) =
  if o.weight_g > 30_000 then Error (`Too_heavy (o.weight_g / 1000))
  else Ok (o, a)

let ( let* ) = Result.bind

(* No error type is declared anywhere.  Hover over [ship] in the editor: the
   compiler has inferred the union of every error that can happen. *)
let ship id =
  let* o = find_order id in
  let* o = check_paid o in
  let* o, a = check_address o in
  let* o, a = check_weight (o, a) in
  Ok (Printf.sprintf "order %d ships to %s" o.id a)

(* [< ...] means "I can handle these, and no others".  If [ship] gains a new
   kind of error, this function stops compiling until it learns about it. *)
let error_message :
    [< `No_such_order of int
    | `Unpaid of int
    | `Address_missing
    | `Too_heavy of int ] ->
    string = function
  | `No_such_order id -> Printf.sprintf "no order numbered %d" id
  | `Unpaid id -> Printf.sprintf "order %d is not paid yet" id
  | `Address_missing -> "the order has no address"
  | `Too_heavy kg -> Printf.sprintf "%d kg is too heavy for the courier" kg

let ship_message id =
  match ship id with Ok s -> s | Error e -> error_message e
