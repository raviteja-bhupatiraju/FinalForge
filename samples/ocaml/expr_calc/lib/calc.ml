(* A small calculator in three steps: text -> tokens -> tree -> number.
   Each step is a function over an algebraic data type. *)

type token = Num of float | Plus | Minus | Star | Slash | LParen | RParen

type expr =
  | Number of float
  | Neg of expr
  | Binary of char * expr * expr

exception Parse_error of string

(* Step 1: split the text into tokens. [go] is tail recursive. *)
let tokenize s =
  let n = String.length s in
  let is_number_char = function '0' .. '9' | '.' -> true | _ -> false in
  let rec number_end j = if j < n && is_number_char s.[j] then number_end (j + 1) else j in
  let rec go i acc =
    if i >= n then List.rev acc
    else
      match s.[i] with
      | ' ' | '\t' -> go (i + 1) acc
      | '+' -> go (i + 1) (Plus :: acc)
      | '-' -> go (i + 1) (Minus :: acc)
      | '*' -> go (i + 1) (Star :: acc)
      | '/' -> go (i + 1) (Slash :: acc)
      | '(' -> go (i + 1) (LParen :: acc)
      | ')' -> go (i + 1) (RParen :: acc)
      | '0' .. '9' | '.' ->
          let j = number_end i in
          let text = String.sub s i (j - i) in
          (match float_of_string_opt text with
          | Some x -> go j (Num x :: acc)
          | None -> raise (Parse_error (Printf.sprintf "bad number %S" text)))
      | c -> raise (Parse_error (Printf.sprintf "unexpected character %C" c))
  in
  go 0 []

(* Step 2: recursive descent. Each function returns the tree it read and the
   tokens that are left. The grammar:
     expr   = term   (('+' | '-') term)*
     term   = factor (('*' | '/') factor)*
     factor = number | '-' factor | '(' expr ')' *)
let rec parse_expr tokens =
  let lhs, rest = parse_term tokens in
  more_terms lhs rest

and more_terms lhs = function
  | Plus :: rest ->
      let rhs, rest = parse_term rest in
      more_terms (Binary ('+', lhs, rhs)) rest
  | Minus :: rest ->
      let rhs, rest = parse_term rest in
      more_terms (Binary ('-', lhs, rhs)) rest
  | rest -> (lhs, rest)

and parse_term tokens =
  let lhs, rest = parse_factor tokens in
  more_factors lhs rest

and more_factors lhs = function
  | Star :: rest ->
      let rhs, rest = parse_factor rest in
      more_factors (Binary ('*', lhs, rhs)) rest
  | Slash :: rest ->
      let rhs, rest = parse_factor rest in
      more_factors (Binary ('/', lhs, rhs)) rest
  | rest -> (lhs, rest)

and parse_factor = function
  | Num x :: rest -> (Number x, rest)
  | Minus :: rest ->
      let e, rest = parse_factor rest in
      (Neg e, rest)
  | LParen :: rest -> (
      let e, rest = parse_expr rest in
      match rest with
      | RParen :: rest -> (e, rest)
      | _ -> raise (Parse_error "expected )"))
  | _ -> raise (Parse_error "expected a number or (")

let parse s =
  match parse_expr (tokenize s) with
  | e, [] -> e
  | _ -> raise (Parse_error "unexpected input after the expression")

(* Step 3: evaluate. Errors travel in the result, not as exceptions. *)
let rec eval = function
  | Number x -> Ok x
  | Neg e -> Result.map Float.neg (eval e)
  | Binary (op, a, b) -> (
      match (eval a, eval b) with
      | Ok x, Ok y -> (
          match op with
          | '+' -> Ok (x +. y)
          | '-' -> Ok (x -. y)
          | '*' -> Ok (x *. y)
          | '/' -> if y = 0.0 then Error "division by zero" else Ok (x /. y)
          | _ -> Error "unknown operator")
      | (Error _ as e), _ | _, (Error _ as e) -> e)

let calc s = try eval (parse s) with Parse_error m -> Error m

let rec to_string = function
  | Number x -> Printf.sprintf "%g" x
  | Neg e -> "-" ^ to_string e
  | Binary (op, a, b) -> Printf.sprintf "(%s %c %s)" (to_string a) op (to_string b)
