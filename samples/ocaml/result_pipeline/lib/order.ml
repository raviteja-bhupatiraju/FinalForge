(* Errors as values.

   Real programs fail in boring ways: a typo in a product code, a quantity
   that is not a number, a coupon that expired.  OCaml makes you say so in the
   type: a function that can fail returns [('a, 'e) result], and the caller has
   to deal with both cases.  No surprise exceptions.

   This file builds the same order checker three ways, each a little more
   powerful:
     1. [process]      stops at the first problem        (let* with Result)
     2. [process_all]  reports every problem at once     (let+ / and+ applicative)
     3. [unit_price_pair] shows the same idea with Option *)

(* ---- the data ---------------------------------------------------------- *)

type item = { name : string; cents : int; stock : int }

let catalog =
  [
    ("TEA-GRN", { name = "Green tea, 100 g"; cents = 650; stock = 40 });
    ("COF-DRK", { name = "Dark roast coffee, 250 g"; cents = 1125; stock = 12 });
    ("OIL-OLV", { name = "Olive oil, 500 ml"; cents = 1490; stock = 5 });
    ("HON-WLD", { name = "Wildflower honey"; cents = 899; stock = 0 });
  ]

let coupons = [ ("HARBOR10", 10); ("WELCOME", 5) ]

type error =
  | Empty_order
  | Malformed of string
  | Unknown_sku of string
  | Bad_quantity of string * int
  | Out_of_stock of { sku : string; wanted : int; have : int }
  | Bad_coupon of string

let error_to_string = function
  | Empty_order -> "the order has no lines"
  | Malformed text -> Printf.sprintf "cannot read line %S (use: SKU x QTY)" text
  | Unknown_sku sku -> Printf.sprintf "unknown product %s" sku
  | Bad_quantity (sku, q) ->
      Printf.sprintf "%s: quantity %d is not allowed" sku q
  | Out_of_stock { sku; wanted; have } ->
      Printf.sprintf "%s: wanted %d but only %d in stock" sku wanted have
  | Bad_coupon c -> Printf.sprintf "coupon %S is not valid" c

(* ---- binding operators ------------------------------------------------- *)

(* [let*] reads as "and then".  If the left side is [Ok x], continue with x;
   if it is [Error e], stop and return that error unchanged. *)
let ( let* ) = Result.bind

(* [let+] is the same but the body returns a plain value, not a result. *)
let ( let+ ) r f = Result.map f r

(* [traverse f xs] applies a failing function to every element and stops at the
   first failure.  It turns "a list of results" inside out into "a result of a
   list".  Learn this one; it shows up everywhere. *)
let traverse f xs =
  let rec go acc = function
    | [] -> Ok (List.rev acc)
    | x :: rest ->
        let* y = f x in
        go (y :: acc) rest
  in
  go [] xs

(* ---- step by step ------------------------------------------------------ *)

type line = { sku : string; qty : int }
type priced = { line : line; item : item; total : int }

(* "TEA-GRN x 3" -> {sku="TEA-GRN"; qty=3}.  [Option.to_result] converts "no
   answer" into a specific error. *)
let parse_line text =
  match String.split_on_char ' ' text |> List.filter (( <> ) "") with
  | [ sku; "x"; n ] ->
      let* qty =
        int_of_string_opt n |> Option.to_result ~none:(Malformed text)
      in
      if qty < 1 || qty > 99 then Error (Bad_quantity (sku, qty))
      else Ok { sku; qty }
  | _ -> Error (Malformed text)

let price_line (l : line) =
  let* item =
    List.assoc_opt l.sku catalog |> Option.to_result ~none:(Unknown_sku l.sku)
  in
  let* () =
    if l.qty > item.stock then
      Error (Out_of_stock { sku = l.sku; wanted = l.qty; have = item.stock })
    else Ok ()
  in
  Ok { line = l; item; total = item.cents * l.qty }

let discount_percent = function
  | None -> Ok 0
  | Some code ->
      List.assoc_opt code coupons |> Option.to_result ~none:(Bad_coupon code)

type receipt = {
  lines : priced list;
  subtotal : int;
  percent : int;
  total : int;
}

(* 1. Stop at the first problem.  Read it as a recipe: parse, price, apply the
   coupon, done.  Each [let*] line can bail out with an error. *)
let process ?coupon texts =
  let* lines = traverse parse_line texts in
  let* () = if lines = [] then Error Empty_order else Ok () in
  let* priced = traverse price_line lines in
  let* percent = discount_percent coupon in
  let subtotal =
    List.fold_left (fun acc (p : priced) -> acc + p.total) 0 priced
  in
  Ok
    {
      lines = priced;
      subtotal;
      percent;
      total = subtotal - (subtotal * percent / 100);
    }

(* ---- collecting every error -------------------------------------------- *)

(* Sometimes you want ALL the problems, so the customer can fix them in one go.
   [let*] cannot do that: it never runs the second step if the first failed.
   An applicative combines independent checks and appends their errors.
   The [and+] operator is what makes [let+ a = .. and+ b = ..] work. *)
module Validation = struct
  let ( let+ ) r f = Result.map f r

  let ( and+ ) a b =
    match (a, b) with
    | Ok x, Ok y -> Ok (x, y)
    | Error e1, Error e2 -> Error (e1 @ e2)
    | Error e, Ok _ | Ok _, Error e -> Error e

  (* Check many things independently, keep all failures. *)
  let all rs =
    List.fold_right
      (fun r acc ->
        let+ x = r and+ xs = acc in
        x :: xs)
      rs (Ok [])
end

let one_error r = Result.map_error (fun e -> [ e ]) r

(* 2. Report everything that is wrong with the order. *)
let process_all ?coupon texts =
  if texts = [] then Error [ Empty_order ]
  else
    let open Validation in
    let+ priced =
      all
        (List.map
           (fun t ->
             one_error
               (let* l = parse_line t in
                price_line l))
           texts)
    and+ percent = one_error (discount_percent coupon) in
    let subtotal =
      List.fold_left (fun acc (p : priced) -> acc + p.total) 0 priced
    in
    {
      lines = priced;
      subtotal;
      percent;
      total = subtotal - (subtotal * percent / 100);
    }

(* ---- the same idea with Option ----------------------------------------- *)

(* For [option], [let*] means "and then, if there was an answer".  Shadow the
   operator locally so it does not leak into the rest of the file. *)
let unit_price_pair a b =
  let ( let* ) = Option.bind in
  let* x = List.assoc_opt a catalog in
  let* y = List.assoc_opt b catalog in
  Some (x.cents, y.cents)

(* ---- showing results --------------------------------------------------- *)

let money cents = Printf.sprintf "$%d.%02d" (cents / 100) (cents mod 100)

let receipt_to_string r =
  let line p =
    Printf.sprintf "  %-26s x%-2d %9s" p.item.name p.line.qty (money p.total)
  in
  String.concat "\n"
    (List.map line r.lines
    @ [
        Printf.sprintf "  %-30s %9s" "subtotal" (money r.subtotal);
        Printf.sprintf "  %-30s %9s"
          (Printf.sprintf "coupon (%d%%)" r.percent)
          ("-" ^ money (r.subtotal - r.total));
        Printf.sprintf "  %-30s %9s" "TOTAL" (money r.total);
      ])
