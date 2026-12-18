(* Running programs.  A closure pairs a function with the scope it was made in.
   The scope maps names to LAZY values, which is how [let rec] works: the
   name is defined in terms of itself, and laziness lets the definition
   refer to its own, not-yet-finished result. *)

open Syntax
module SMap = Map.Make (String)

type value =
  | VInt of int
  | VBool of bool
  | VList of value list
  | VClosure of string * expr * env
  | VPrim of (value -> value)

and env = value Lazy.t SMap.t

exception Runtime_error of string

let rec show = function
  | VInt n -> string_of_int n
  | VBool b -> string_of_bool b
  | VList xs -> "[" ^ String.concat "; " (List.map show xs) ^ "]"
  | VClosure _ | VPrim _ -> "<function>"

let int2 f =
  VPrim
    (function
    | VInt a ->
        VPrim
          (function
          | VInt b -> f a b
          | _ -> raise (Runtime_error "expected int"))
    | _ -> raise (Runtime_error "expected int"))

let initial_env : env =
  let v x = Lazy.from_val x in
  SMap.of_list
    [
      ("+", v (int2 (fun a b -> VInt (a + b))));
      ("-", v (int2 (fun a b -> VInt (a - b))));
      ("*", v (int2 (fun a b -> VInt (a * b))));
      ("<", v (int2 (fun a b -> VBool (a < b))));
      ("==", v (int2 (fun a b -> VBool (a = b))));
      ( "not",
        v
          (VPrim
             (function
             | VBool b -> VBool (not b)
             | _ -> raise (Runtime_error "expected bool"))) );
      ("nil", v (VList []));
      ( "cons",
        v
          (VPrim
             (fun x ->
               VPrim
                 (function
                 | VList xs -> VList (x :: xs)
                 | _ -> raise (Runtime_error "expected list")))) );
      ( "head",
        v
          (VPrim
             (function
             | VList (x :: _) -> x
             | _ -> raise (Runtime_error "head of an empty list"))) );
      ( "tail",
        v
          (VPrim
             (function
             | VList (_ :: xs) -> VList xs
             | _ -> raise (Runtime_error "tail of an empty list"))) );
      ( "isnil",
        v
          (VPrim
             (function
             | VList xs -> VBool (xs = [])
             | _ -> raise (Runtime_error "expected list"))) );
    ]

let rec eval (env : env) = function
  | Int n -> VInt n
  | Bool b -> VBool b
  | Var x -> Lazy.force (SMap.find x env)
  | Lam (x, body) -> VClosure (x, body, env)
  | App (f, a) -> (
      match eval env f with
      | VClosure (x, body, cenv) ->
          eval (SMap.add x (Lazy.from_val (eval env a)) cenv) body
      | VPrim fn -> fn (eval env a)
      | _ -> raise (Runtime_error "not a function"))
  | Let (x, e1, e2) -> eval (SMap.add x (Lazy.from_val (eval env e1)) env) e2
  | Let_rec (x, e1, e2) ->
      let rec self = lazy (eval (SMap.add x self env) e1) in
      eval (SMap.add x self env) e2
  | If (c, a, b) -> (
      match eval env c with
      | VBool true -> eval env a
      | VBool false -> eval env b
      | _ -> raise (Runtime_error "if needs a bool"))

let run (e : expr) : (value, string) result =
  try Ok (eval initial_env e) with Runtime_error m -> Error m
