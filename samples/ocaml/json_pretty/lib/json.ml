(* JSON as an algebraic data type.

   A JSON document is exactly one of six things.  A variant type says that
   directly, and the compiler then checks every [match] over it: forget a case
   and you get a warning, not a crash at run time. *)

type t =
  | Null
  | Bool of bool
  | Number of float
  | String of string
  | Array of t list
  | Object of (string * t) list

(* ------------------------------------------------------------------------ *)
(* Printing                                                                 *)
(* ------------------------------------------------------------------------ *)

(* Escape the characters JSON does not allow inside a string. *)
let escape s =
  let b = Buffer.create (String.length s + 2) in
  String.iter
    (function
      | '"' -> Buffer.add_string b "\\\""
      | '\\' -> Buffer.add_string b "\\\\"
      | '\n' -> Buffer.add_string b "\\n"
      | '\t' -> Buffer.add_string b "\\t"
      | c when Char.code c < 0x20 ->
          Buffer.add_string b (Printf.sprintf "\\u%04x" (Char.code c))
      | c -> Buffer.add_char b c)
    s;
  Buffer.contents b

let number_to_string f =
  if Float.is_integer f && Float.abs f < 1e15 then Printf.sprintf "%.0f" f
  else Printf.sprintf "%.12g" f

(* [to_compact] is the simplest possible printer: one case per constructor,
   and the recursive cases call [to_compact] on the children.  This shape,
   "a function that follows the shape of the type", is the heart of OCaml. *)
let rec to_compact = function
  | Null -> "null"
  | Bool b -> string_of_bool b
  | Number f -> number_to_string f
  | String s -> "\"" ^ escape s ^ "\""
  | Array xs -> "[" ^ String.concat "," (List.map to_compact xs) ^ "]"
  | Object kvs ->
      let field (k, v) = "\"" ^ escape k ^ "\":" ^ to_compact v in
      "{" ^ String.concat "," (List.map field kvs) ^ "}"

(* [pretty] keeps a value on one line when it fits in [width] columns and
   breaks it across lines when it does not.  The [indent] argument is the
   column the value starts at; children go two columns further in. *)
let pretty ?(width = 60) v =
  let b = Buffer.create 256 in
  let add = Buffer.add_string b in
  (* One helper for both arrays and objects: print the items separated by
     commas, each on its own line. *)
  let block indent opening closing items print_item =
    add opening;
    add "\n";
    List.iteri
      (fun i item ->
        if i > 0 then add ",\n";
        add (String.make (indent + 2) ' ');
        print_item item)
      items;
    add "\n";
    add (String.make indent ' ');
    add closing
  in
  let rec go indent v =
    let flat = to_compact v in
    if String.length flat + indent <= width then add flat
    else
      match v with
      | Array xs -> block indent "[" "]" xs (go (indent + 2))
      | Object kvs ->
          block indent "{" "}" kvs (fun (k, x) ->
              add ("\"" ^ escape k ^ "\": ");
              go (indent + 2) x)
      | Null | Bool _ | Number _ | String _ -> add flat
  in
  go 0 v;
  Buffer.contents b

(* ------------------------------------------------------------------------ *)
(* Parsing                                                                  *)
(* ------------------------------------------------------------------------ *)

(* [let*] is "and then, if that worked": it unwraps an [Ok] and passes any
   [Error] straight through.  It lets the parser read top to bottom without
   a staircase of nested matches. *)
let ( let* ) = Result.bind

(* A small recursive-descent parser.  Every function takes the current
   offset [i] and returns the value it found plus the offset after it. *)
let parse (s : string) : (t, string) result =
  let n = String.length s in
  let err i msg = Error (Printf.sprintf "%s at offset %d" msg i) in
  let rec skip i =
    if i < n && (s.[i] = ' ' || s.[i] = '\n' || s.[i] = '\t' || s.[i] = '\r')
    then skip (i + 1)
    else i
  in
  let expect i c =
    let i = skip i in
    if i < n && s.[i] = c then Ok (i + 1)
    else err i (Printf.sprintf "expected %C" c)
  in
  let literal i word v =
    let len = String.length word in
    if i + len <= n && String.sub s i len = word then Ok (v, i + len)
    else err i ("expected " ^ word)
  in
  (* Strings: copy characters until the closing quote, decoding escapes. *)
  let string_lit i =
    let b = Buffer.create 16 in
    let rec go i =
      if i >= n then err i "unterminated string"
      else
        match s.[i] with
        | '"' -> Ok (Buffer.contents b, i + 1)
        | '\\' when i + 1 < n -> (
            match s.[i + 1] with
            | '"' ->
                Buffer.add_char b '"';
                go (i + 2)
            | '\\' ->
                Buffer.add_char b '\\';
                go (i + 2)
            | '/' ->
                Buffer.add_char b '/';
                go (i + 2)
            | 'n' ->
                Buffer.add_char b '\n';
                go (i + 2)
            | 't' ->
                Buffer.add_char b '\t';
                go (i + 2)
            | 'r' ->
                Buffer.add_char b '\r';
                go (i + 2)
            | 'u' when i + 5 < n -> (
                match int_of_string_opt ("0x" ^ String.sub s (i + 2) 4) with
                | Some code ->
                    Buffer.add_utf_8_uchar b (Uchar.of_int code);
                    go (i + 6)
                | None -> err i "bad \\u escape")
            | c -> err i (Printf.sprintf "bad escape \\%c" c))
        | c ->
            Buffer.add_char b c;
            go (i + 1)
    in
    go i
  in
  let number i =
    let j = ref i in
    while !j < n && String.contains "+-.eE0123456789" s.[!j] do
      incr j
    done;
    match float_of_string_opt (String.sub s i (!j - i)) with
    | Some f -> Ok (Number f, !j)
    | None -> err i "bad number"
  in
  let rec value i =
    let i = skip i in
    if i >= n then err i "unexpected end of input"
    else
      match s.[i] with
      | 'n' -> literal i "null" Null
      | 't' -> literal i "true" (Bool true)
      | 'f' -> literal i "false" (Bool false)
      | '"' ->
          let* str, j = string_lit (i + 1) in
          Ok (String str, j)
      | '[' -> array (i + 1)
      | '{' -> obj (i + 1)
      | '-' | '0' .. '9' -> number i
      | c -> err i (Printf.sprintf "unexpected %C" c)
  and array i =
    let i = skip i in
    if i < n && s.[i] = ']' then Ok (Array [], i + 1)
    else
      let rec elements i acc =
        let* v, i = value i in
        let i = skip i in
        if i < n && s.[i] = ',' then elements (i + 1) (v :: acc)
        else if i < n && s.[i] = ']' then Ok (Array (List.rev (v :: acc)), i + 1)
        else err i "expected ',' or ']'"
      in
      elements i []
  and obj i =
    let i = skip i in
    if i < n && s.[i] = '}' then Ok (Object [], i + 1)
    else
      let rec members i acc =
        let* i = expect i '"' in
        let* key, i = string_lit i in
        let* i = expect i ':' in
        let* v, i = value i in
        let i = skip i in
        if i < n && s.[i] = ',' then members (i + 1) ((key, v) :: acc)
        else if i < n && s.[i] = '}' then
          Ok (Object (List.rev ((key, v) :: acc)), i + 1)
        else err i "expected ',' or '}'"
      in
      members i []
  in
  let* v, i = value 0 in
  let i = skip i in
  if i = n then Ok v else err i "extra text after the value"

(* ------------------------------------------------------------------------ *)
(* Queries                                                                  *)
(* ------------------------------------------------------------------------ *)

(* [get ["orders"; "0"; "customer"] doc] walks into objects by key and arrays
   by index.  Each step is an [option]: "no such key" is a normal answer. *)
let rec get path v =
  match (path, v) with
  | [], v -> Some v
  | key :: rest, Object kvs -> Option.bind (List.assoc_opt key kvs) (get rest)
  | idx :: rest, Array xs -> (
      match int_of_string_opt idx with
      | Some i -> Option.bind (List.nth_opt xs i) (get rest)
      | None -> None)
  | _ :: _, (Null | Bool _ | Number _ | String _) -> None

(* [map_numbers f v] rebuilds the tree with every number changed. *)
let rec map_numbers f = function
  | Number x -> Number (f x)
  | Array xs -> Array (List.map (map_numbers f) xs)
  | Object kvs -> Object (List.map (fun (k, x) -> (k, map_numbers f x)) kvs)
  | (Null | Bool _ | String _) as v -> v

(* [depth] is the longest path from the root to a leaf. *)
let rec depth = function
  | Array xs -> 1 + List.fold_left (fun m x -> max m (depth x)) 0 xs
  | Object kvs -> 1 + List.fold_left (fun m (_, x) -> max m (depth x)) 0 kvs
  | Null | Bool _ | Number _ | String _ -> 0
