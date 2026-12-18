(* First-class modules: choosing a module while the program runs.

   Normally modules are fixed when you write the program, like a table of
   contents.  [(module M : S)] packs a module into an ordinary value that you can
   put in a list, return from a function, or look up by name.  [(val x)] unpacks
   it again.  This is the standard OCaml answer to "plug-ins". *)

type line = { sku : string; qty : int; cents : int }
type cart = line list

(* The interface every pricing rule must satisfy. *)
module type RULE = sig
  val name : string

  (* Cents to add (positive) or take off (negative). *)
  val adjust : cart -> int
end

let subtotal (cart : cart) =
  List.fold_left (fun acc l -> acc + (l.qty * l.cents)) 0 cart

(* ---- Rules as ordinary modules ---------------------------------------- *)

module Bulk_tea : RULE = struct
  let name = "10% off 5+ green tea"

  let adjust cart =
    cart
    |> List.filter (fun l -> l.sku = "TEA-GRN" && l.qty >= 5)
    |> List.fold_left (fun acc l -> acc - (l.qty * l.cents / 10)) 0
end

module Free_delivery : RULE = struct
  let name = "free delivery over $50"
  let adjust cart = if subtotal cart >= 5000 then -500 else 0
end

module Delivery_fee : RULE = struct
  let name = "delivery fee"
  let adjust _ = 500
end

(* ---- Rules made by functions ------------------------------------------ *)

(* A function that RETURNS a module.  The result type is [(module RULE)];
   the module on the right is built from the function's arguments. *)
let percent_off ~sku ~percent : (module RULE) =
  (module struct
    let name = Printf.sprintf "%d%% off %s" percent sku

    let adjust cart =
      cart
      |> List.filter (fun l -> l.sku = sku)
      |> List.fold_left (fun acc l -> acc - (l.qty * l.cents * percent / 100)) 0
  end)

(* A registry: names to modules, found at run time. *)
let registry : (string * (module RULE)) list =
  [
    ("bulk-tea", (module Bulk_tea));
    ("free-delivery", (module Free_delivery));
    ("delivery-fee", (module Delivery_fee));
    ("coffee-sale", percent_off ~sku:"COF-DRK" ~percent:20);
  ]

let find_rule name = List.assoc_opt name registry

(* Applying a rule: unpack the module with a pattern in the parameter. *)
let apply_rule ((module R : RULE) : (module RULE)) cart = (R.name, R.adjust cart)

let total rules cart =
  List.fold_left
    (fun acc r -> acc + snd (apply_rule r cart))
    (subtotal cart) rules

(* ---- Report formats chosen at run time -------------------------------- *)

module type FORMAT = sig
  val render : (string * int) list -> string
end

let money c =
  Printf.sprintf "%s$%d.%02d"
    (if c < 0 then "-" else "")
    (abs c / 100)
    (abs c mod 100)

module Text : FORMAT = struct
  let render rows =
    String.concat "\n"
      (List.map (fun (n, c) -> Printf.sprintf "%-28s %9s" n (money c)) rows)
end

module Csv : FORMAT = struct
  let render rows =
    String.concat "\n"
      ("rule,cents" :: List.map (fun (n, c) -> Printf.sprintf "%s,%d" n c) rows)
end

let format_of_name : string -> (module FORMAT) option = function
  | "text" -> Some (module Text)
  | "csv" -> Some (module Csv)
  | _ -> None

(* A report: the subtotal, each rule's effect, and the total.  The format is a
   first-class module passed like any other argument. *)
let report (module F : FORMAT) rules cart =
  let rows =
    (("subtotal", subtotal cart) :: List.map (fun r -> apply_rule r cart) rules)
    @ [ ("TOTAL", total rules cart) ]
  in
  F.render rows
