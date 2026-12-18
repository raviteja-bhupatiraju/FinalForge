(* The domain: inventory items, read from JSON.

   [[@@deriving show, eq, ord]] asks a PPX (a code generator that runs while
   compiling) to write [pp_item]/[show_item], [equal_item] and [compare_item] for
   us, so tests and debugging output come for free.  Hover over [show_item] in
   the editor to see the generated signature. *)

type category = Tea | Coffee | Pantry [@@deriving show, eq, ord]

type item = {
  sku : string;
  name : string;
  category : category;
  price_cents : int;
  stock : int;
}
[@@deriving show, eq, ord]

let category_of_string s =
  match String.lowercase_ascii s with
  | "tea" -> Some Tea
  | "coffee" -> Some Coffee
  | "pantry" -> Some Pantry
  | _ -> None

let category_to_string = function
  | Tea -> "tea"
  | Coffee -> "coffee"
  | Pantry -> "pantry"

(* ---- JSON in and out with Yojson ---------------------------------------- *)

(* Built-in data, so the tool works with no file. *)
let sample_json =
  {|[
  {"sku": "TEA-GRN", "name": "Green tea, 100 g", "category": "tea", "price_cents": 650, "stock": 40},
  {"sku": "TEA-EGR", "name": "Earl Grey, 100 g", "category": "tea", "price_cents": 720, "stock": 6},
  {"sku": "COF-DRK", "name": "Dark roast coffee, 250 g", "category": "coffee", "price_cents": 1125, "stock": 12},
  {"sku": "COF-DEC", "name": "Decaf coffee, 250 g", "category": "coffee", "price_cents": 1190, "stock": 3},
  {"sku": "OIL-OLV", "name": "Olive oil, 500 ml", "category": "pantry", "price_cents": 1490, "stock": 5},
  {"sku": "HON-WLD", "name": "Wildflower honey", "category": "pantry", "price_cents": 899, "stock": 0},
  {"sku": "SLT-SEA", "name": "Sea salt flakes", "category": "pantry", "price_cents": 450, "stock": 25}
]|}

let ( let* ) = Result.bind

let item_of_json (j : Yojson.Safe.t) : (item, string) result =
  let open Yojson.Safe.Util in
  try
    let str k = member k j |> to_string and int k = member k j |> to_int in
    let cat = str "category" in
    match category_of_string cat with
    | None -> Error (Printf.sprintf "unknown category %S" cat)
    | Some category ->
        Ok
          {
            sku = str "sku";
            name = str "name";
            category;
            price_cents = int "price_cents";
            stock = int "stock";
          }
  with Type_error (msg, _) -> Error msg

(* [traverse] again: stop at the first bad item. *)
let rec traverse f = function
  | [] -> Ok []
  | x :: xs ->
      let* y = f x in
      let* ys = traverse f xs in
      Ok (y :: ys)

let parse_items (text : string) : (item list, string) result =
  match Yojson.Safe.from_string text with
  | exception Yojson.Json_error msg -> Error ("invalid JSON: " ^ msg)
  | `List items -> traverse item_of_json items
  | _ -> Error "expected a JSON array of items"

let item_to_json (i : item) : Yojson.Safe.t =
  `Assoc
    [
      ("sku", `String i.sku);
      ("name", `String i.name);
      ("category", `String (category_to_string i.category));
      ("price_cents", `Int i.price_cents);
      ("stock", `Int i.stock);
    ]

let to_json_string items =
  Yojson.Safe.pretty_to_string (`List (List.map item_to_json items))

(* ---- queries -------------------------------------------------------------- *)

type sort_key = By_name | By_price | By_stock

let sort_by key items =
  let cmp =
    match key with
    | By_name -> fun a b -> compare a.name b.name
    | By_price -> fun a b -> compare b.price_cents a.price_cents
    | By_stock -> fun a b -> compare a.stock b.stock
  in
  List.sort cmp items

let in_category c items =
  List.filter (fun i -> equal_category i.category c) items

let low_stock ~threshold items =
  List.filter (fun i -> i.stock <= threshold) items

let find sku items =
  List.find_opt (fun i -> i.sku = String.uppercase_ascii sku) items

let total_value items =
  List.fold_left (fun acc i -> acc + (i.price_cents * i.stock)) 0 items

let money c = Printf.sprintf "$%d.%02d" (c / 100) (c mod 100)

let table items =
  let row i =
    Printf.sprintf "%-8s %-26s %-7s %9s %5d" i.sku i.name
      (category_to_string i.category)
      (money i.price_cents) i.stock
  in
  String.concat "\n"
    (Printf.sprintf "%-8s %-26s %-7s %9s %5s" "SKU" "NAME" "TYPE" "PRICE"
       "STOCK"
    :: List.map row items)
