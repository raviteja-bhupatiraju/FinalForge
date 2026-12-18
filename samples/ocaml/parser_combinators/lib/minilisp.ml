(* A tiny Lisp: reader (with the parser library) and evaluator.

   Lisp is the friendliest language to implement: its syntax is just nested
   lists, [(+ 1 (+ 2 3))], so the parser is ten lines.  The evaluator shows
   closures (functions that remember where they were made), recursion and an
   environment, all in about a page. *)

module SMap = Map.Make (String)

type value =
  | Int of int
  | Bool of bool
  | Sym of string
  | List of value list
  | Closure of
      string list * value * value SMap.t (* parameters, body, captured scope *)
  | Prim of string * (value list -> value)

(* ---- the reader -------------------------------------------------------- *)

let rec to_string = function
  | Int n -> string_of_int n
  | Bool true -> "#t"
  | Bool false -> "#f"
  | Sym s -> s
  | List xs -> "(" ^ String.concat " " (List.map to_string xs) ^ ")"
  | Closure (ps, _, _) -> Printf.sprintf "<lambda (%s)>" (String.concat " " ps)
  | Prim (n, _) -> Printf.sprintf "<builtin %s>" n

open Parser

let is_symbol_char c = not (is_space c || c = '(' || c = ')' || c = ';')

(* Atoms: a number first; if that fails ("-" alone, or "foo"), a symbol. *)
let atom : value Parser.t =
  (let+ n = integer in
   Int n)
  <|> label "a symbol"
        (lexeme
           (let+ cs = many1 (satisfy ~expected:"a symbol" is_symbol_char) in
            match string_of_chars cs with
            | "#t" -> Bool true
            | "#f" -> Bool false
            | name -> Sym name))

(* An s-expression is an atom or a parenthesized list of s-expressions.
   [sexp] and [list] call each other, so the parsers are written as
   functions of the input ([fun s i -> ...]): that delays the recursion
   until parsing time instead of looping while the parser is being built. *)
let rec sexp : value Parser.t = fun s i -> (atom <|> list) s i

and list : value Parser.t =
 fun s i ->
  (let+ xs = between (symbol '(') (symbol ')') (many sexp) in
   List xs)
    s i

let read_all text : (value list, string) result = run (many sexp) text

(* ---- the evaluator ----------------------------------------------------- *)

exception Runtime of string

let err fmt = Printf.ksprintf (fun m -> raise (Runtime m)) fmt

type interp = (string, value) Hashtbl.t (* top-level definitions *)

let arith name op =
  Prim
    ( name,
      function
      | [ Int a; Int b ] -> Int (op a b)
      | _ -> err "%s expects two numbers" name )

let compare_op name op =
  Prim
    ( name,
      function
      | [ Int a; Int b ] -> Bool (op a b)
      | _ -> err "%s expects two numbers" name )

let builtins : (string * value) list =
  [
    ("+", arith "+" ( + ));
    ("-", arith "-" ( - ));
    ("*", arith "*" ( * ));
    ( "/",
      Prim
        ( "/",
          function
          | [ Int _; Int 0 ] -> err "division by zero"
          | [ Int a; Int b ] -> Int (a / b)
          | _ -> err "/ expects two numbers" ) );
    ("<", compare_op "<" ( < ));
    (">", compare_op ">" ( > ));
    ("=", compare_op "=" ( = ));
    ("list", Prim ("list", fun xs -> List xs));
    ( "car",
      Prim
        ( "car",
          function
          | [ List (x :: _) ] -> x
          | _ -> err "car of an empty or non-list" ) );
    ( "cdr",
      Prim
        ( "cdr",
          function
          | [ List (_ :: xs) ] -> List xs
          | _ -> err "cdr of an empty or non-list" ) );
    ( "cons",
      Prim
        ( "cons",
          function
          | [ x; List xs ] -> List (x :: xs)
          | _ -> err "cons expects a value and a list" ) );
    ( "null?",
      Prim
        ( "null?",
          function
          | [ List [] ] -> Bool true
          | [ _ ] -> Bool false
          | _ -> err "null? expects one value" ) );
  ]

let new_interp () : interp =
  let t = Hashtbl.create 32 in
  List.iter (fun (k, v) -> Hashtbl.replace t k v) builtins;
  t

let rec eval (g : interp) (env : value SMap.t) (v : value) : value =
  match v with
  | Int _ | Bool _ | Closure _ | Prim _ -> v
  | Sym name -> (
      match SMap.find_opt name env with
      | Some x -> x
      | None -> (
          match Hashtbl.find_opt g name with
          | Some x -> x
          | None -> err "unbound variable %s" name))
  | List [] -> v
  | List [ Sym "if"; c; t; e ] -> (
      match eval g env c with Bool false -> eval g env e | _ -> eval g env t)
  | List [ Sym "lambda"; List params; body ] ->
      Closure
        ( List.map (function Sym p -> p | _ -> err "bad parameter") params,
          body,
          env )
  | List [ Sym "let"; List bindings; body ] ->
      let env' =
        List.fold_left
          (fun acc b ->
            match b with
            | List [ Sym n; e ] -> SMap.add n (eval g env e) acc
            | _ -> err "bad let binding")
          env bindings
      in
      eval g env' body
  | List (Sym "begin" :: es) ->
      List.fold_left (fun _ e -> eval g env e) (List []) es
  | List (f :: args) -> apply g (eval g env f) (List.map (eval g env) args)

and apply g f args =
  match f with
  | Prim (_, fn) -> fn args
  | Closure (params, body, captured) ->
      if List.length params <> List.length args then
        err "expected %d arguments but got %d" (List.length params)
          (List.length args)
      else
        eval g
          (List.fold_left2 (fun m p a -> SMap.add p a m) captured params args)
          body
  | other -> err "%s is not a function" (to_string other)

(* One top-level form.  [define] writes into the global table, which is how
   a function can call itself: its own name is found there, not in the
   captured scope. *)
let eval_toplevel g = function
  | List [ Sym "define"; Sym name; e ] ->
      Hashtbl.replace g name (eval g SMap.empty e);
      Sym name
  | List [ Sym "define"; List (Sym name :: params); body ] ->
      Hashtbl.replace g name
        (eval g SMap.empty (List [ Sym "lambda"; List params; body ]));
      Sym name
  | e -> eval g SMap.empty e

(* Parse a program, run each form, and return every result.  Exceptions are
   convenient while evaluating, but we turn them into [Error] at the edge. *)
let run_program ?(interp = new_interp ()) text : (value list, string) result =
  match read_all text with
  | Error e -> Error ("syntax: " ^ e)
  | Ok forms -> (
      try Ok (List.map (eval_toplevel interp) forms) with
      | Runtime m -> Error ("runtime: " ^ m)
      | Stack_overflow -> Error "runtime: recursion too deep")
