(* The protocol: PURE code, no sockets.

   Good concurrent programs keep the decisions in plain functions and let a
   thin layer do the I/O.  Here [apply] takes the current stock and one
   command and returns the reply and the NEW stock.  It can be tested without
   a network, and the server just calls it. *)

module Store = Map.Make (String)

type command =
  | Stock of string
  | Order of string * int
  | Report
  | Quit
  | Bad of string

let initial : int Store.t =
  Store.of_list
    [ ("TEA-GRN", 40); ("COF-DRK", 12); ("OIL-OLV", 5); ("HON-WLD", 5) ]

let parse (line : string) : command =
  match
    String.split_on_char ' ' (String.trim line) |> List.filter (( <> ) "")
  with
  | [ "STOCK"; sku ] -> Stock sku
  | [ "ORDER"; sku; qty ] -> (
      match int_of_string_opt qty with
      | Some q when q > 0 -> Order (sku, q)
      | _ -> Bad "quantity must be a positive number")
  | [ "REPORT" ] -> Report
  | [ "QUIT" ] -> Quit
  | _ -> Bad ("cannot understand: " ^ String.trim line)

(* Returns the reply line, the new store, and whether the client is leaving. *)
let apply (store : int Store.t) : command -> string * int Store.t * bool =
  function
  | Stock sku -> (
      match Store.find_opt sku store with
      | Some n -> (Printf.sprintf "STOCK %s %d" sku n, store, false)
      | None -> ("ERR unknown-sku " ^ sku, store, false))
  | Order (sku, qty) -> (
      match Store.find_opt sku store with
      | None -> ("ERR unknown-sku " ^ sku, store, false)
      | Some have when have < qty ->
          (Printf.sprintf "ERR out-of-stock %s have=%d" sku have, store, false)
      | Some have ->
          ( Printf.sprintf "OK %s %d left=%d" sku qty (have - qty),
            Store.add sku (have - qty) store,
            false ))
  | Report ->
      ( "REPORT "
        ^ String.concat " "
            (List.map
               (fun (k, v) -> Printf.sprintf "%s=%d" k v)
               (Store.bindings store)),
        store,
        false )
  | Quit -> ("BYE", store, true)
  | Bad why -> ("ERR " ^ why, store, false)
