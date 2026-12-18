(* The language: lambda calculus with numbers, booleans, [let], [let rec], [if]
   and infix arithmetic.  This file is the front door: a tokenizer and a
   recursive-descent parser.  The interesting part is in infer.ml. *)

type expr =
  | Var of string
  | Int of int
  | Bool of bool
  | Lam of string * expr (* fun x -> body *)
  | App of expr * expr (* f x *)
  | Let of string * expr * expr
  | Let_rec of string * expr * expr
  | If of expr * expr * expr

exception Parse_error of string

type token = Id of string | Num of int | Sym of string

let keywords =
  [ "fun"; "let"; "rec"; "in"; "if"; "then"; "else"; "true"; "false" ]

let tokenize (s : string) : token list =
  let n = String.length s in
  let is_alpha c =
    (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c = '_'
  in
  let is_digit c = c >= '0' && c <= '9' in
  let rec go i acc =
    if i >= n then List.rev acc
    else
      match s.[i] with
      | ' ' | '\n' | '\t' -> go (i + 1) acc
      | c when is_digit c ->
          let j = ref i in
          while !j < n && is_digit s.[!j] do
            incr j
          done;
          go !j (Num (int_of_string (String.sub s i (!j - i))) :: acc)
      | c when is_alpha c ->
          let j = ref i in
          while
            !j < n && (is_alpha s.[!j] || is_digit s.[!j] || s.[!j] = '\'')
          do
            incr j
          done;
          go !j (Id (String.sub s i (!j - i)) :: acc)
      | '-' when i + 1 < n && s.[i + 1] = '>' -> go (i + 2) (Sym "->" :: acc)
      | '=' when i + 1 < n && s.[i + 1] = '=' -> go (i + 2) (Sym "==" :: acc)
      | ('(' | ')' | '=' | '+' | '-' | '*' | '<') as c ->
          go (i + 1) (Sym (String.make 1 c) :: acc)
      | c -> raise (Parse_error (Printf.sprintf "unexpected character %C" c))
  in
  go 0 []

(* Each parsing function takes the remaining tokens and returns the
   expression it read plus the tokens left over. *)
let parse (text : string) : (expr, string) result =
  let expect tok = function
    | t :: rest when t = tok -> rest
    | _ ->
        raise
          (Parse_error
             (match tok with
             | Sym s | Id s -> "expected " ^ s
             | Num _ -> "expected a number"))
  in
  let ident = function
    | Id x :: rest when not (List.mem x keywords) -> (x, rest)
    | _ -> raise (Parse_error "expected a name")
  in
  let binop op a b = App (App (Var op, a), b) in
  let rec expr = function
    | Id "fun" :: rest ->
        let x, rest = ident rest in
        let body, rest = expr (expect (Sym "->") rest) in
        (Lam (x, body), rest)
    | Id "let" :: Id "rec" :: rest ->
        let x, rest = ident rest in
        let e1, rest = expr (expect (Sym "=") rest) in
        let e2, rest = expr (expect (Id "in") rest) in
        (Let_rec (x, e1, e2), rest)
    | Id "let" :: rest ->
        let x, rest = ident rest in
        let e1, rest = expr (expect (Sym "=") rest) in
        let e2, rest = expr (expect (Id "in") rest) in
        (Let (x, e1, e2), rest)
    | Id "if" :: rest ->
        let c, rest = expr rest in
        let a, rest = expr (expect (Id "then") rest) in
        let b, rest = expr (expect (Id "else") rest) in
        (If (c, a, b), rest)
    | toks -> comparison toks
  (* Precedence, loosest to tightest: comparison, + -, *, application. *)
  and comparison toks =
    let a, rest = additive toks in
    match rest with
    | Sym (("<" | "==") as op) :: rest ->
        let b, rest = additive rest in
        (binop op a b, rest)
    | _ -> (a, rest)
  and additive toks =
    let rec loop a = function
      | Sym (("+" | "-") as op) :: rest ->
          let b, rest = multiplicative rest in
          loop (binop op a b) rest
      | rest -> (a, rest)
    in
    let a, rest = multiplicative toks in
    loop a rest
  and multiplicative toks =
    let rec loop a = function
      | Sym "*" :: rest ->
          let b, rest = application rest in
          loop (binop "*" a b) rest
      | rest -> (a, rest)
    in
    let a, rest = application toks in
    loop a rest
  and application toks =
    let rec loop f = function
      | (Num _ | Sym "(" | Id _) :: _ as toks when starts_atom toks ->
          let a, rest = atom toks in
          loop (App (f, a)) rest
      | rest -> (f, rest)
    in
    let f, rest = atom toks in
    loop f rest
  and starts_atom = function
    | Num _ :: _ | Sym "(" :: _ -> true
    | Id x :: _ -> (not (List.mem x keywords)) || x = "true" || x = "false"
    | _ -> false
  and atom = function
    | Num n :: rest -> (Int n, rest)
    | Id "true" :: rest -> (Bool true, rest)
    | Id "false" :: rest -> (Bool false, rest)
    | Id x :: rest when not (List.mem x keywords) -> (Var x, rest)
    | Sym "(" :: rest ->
        let e, rest = expr rest in
        (e, expect (Sym ")") rest)
    | _ -> raise (Parse_error "expected an expression")
  in
  try
    match expr (tokenize text) with
    | e, [] -> Ok e
    | _ -> Error "unexpected text after the expression"
  with Parse_error m -> Error m
