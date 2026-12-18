(* Hindley-Milner type inference (Algorithm W).

   You never write a type in the little language: [fun x -> x + 1] is just
   that.  Inference works out [int -> int] by itself.  The idea in three steps:

   1. Give every unknown a fresh type VARIABLE.
   2. Walk the program; each construct adds a requirement ("the argument of
      [+] is an int", "both branches of [if] agree").
   3. UNIFY: solve the requirements by finding what each variable must be.
      The answer is a SUBSTITUTION (a map from variables to types).

   Polymorphism comes from [let]: a let-bound name is GENERALIZED, so
   [let id = fun x -> x in ...] gives [id] the type "for all a. a -> a", and
   each use gets its own fresh copy.  OCaml's own checker is this algorithm
   plus many extensions. *)

open Syntax

type ty =
  | TVar of int
  | TCon of string (* int, bool *)
  | TArrow of ty * ty
  | TApp of string * ty list (* list a *)

type scheme = Forall of int list * ty

module IMap = Map.Make (Int)
module ISet = Set.Make (Int)
module SMap = Map.Make (String)

type subst = ty IMap.t

exception Type_error of string

let t_int = TCon "int"
let t_bool = TCon "bool"
let ( @-> ) a b = TArrow (a, b)

(* ---- showing types ---------------------------------------------------- *)

(* Name variables 'a, 'b, ... in order of first appearance, so
   [fun f -> fun x -> f x] prints as [('a -> 'b) -> 'a -> 'b]. *)
let show_ty (t : ty) : string =
  let names = Hashtbl.create 8 in
  let name n =
    match Hashtbl.find_opt names n with
    | Some s -> s
    | None ->
        let i = Hashtbl.length names in
        let s =
          "'"
          ^ String.make 1 (Char.chr (Char.code 'a' + (i mod 26)))
          ^ if i >= 26 then string_of_int (i / 26) else ""
        in
        Hashtbl.add names n s;
        s
  in
  let rec go prec = function
    | TVar n -> name n
    | TCon c -> c
    | TApp (c, [ a ]) -> go 2 a ^ " " ^ c
    | TApp (c, args) ->
        c ^ "(" ^ String.concat ", " (List.map (go 0) args) ^ ")"
    | TArrow (a, b) ->
        (* [let] fixes the order: OCaml evaluates the operands of [^] right to left,
           which would name the variables backwards. *)
        let left = go 1 a in
        let s = left ^ " -> " ^ go 0 b in
        if prec > 0 then "(" ^ s ^ ")" else s
  in
  go 0 t

(* ---- substitutions ---------------------------------------------------- *)

let rec apply (s : subst) = function
  | TVar n as t -> ( match IMap.find_opt n s with Some t' -> t' | None -> t)
  | TCon _ as t -> t
  | TArrow (a, b) -> TArrow (apply s a, apply s b)
  | TApp (c, args) -> TApp (c, List.map (apply s) args)

(* [compose s2 s1]: apply s1 first, then s2. *)
let compose s2 s1 = IMap.union (fun _ a _ -> Some a) (IMap.map (apply s2) s1) s2

let rec ftv = function
  | TVar n -> ISet.singleton n
  | TCon _ -> ISet.empty
  | TArrow (a, b) -> ISet.union (ftv a) (ftv b)
  | TApp (_, args) ->
      List.fold_left (fun acc t -> ISet.union acc (ftv t)) ISet.empty args

let ftv_scheme (Forall (vs, t)) = ISet.diff (ftv t) (ISet.of_list vs)

let apply_scheme s (Forall (vs, t)) =
  Forall (vs, apply (List.fold_left (fun m v -> IMap.remove v m) s vs) t)

type env = scheme SMap.t

let apply_env s (env : env) = SMap.map (apply_scheme s) env

let ftv_env (env : env) =
  SMap.fold (fun _ sc acc -> ISet.union acc (ftv_scheme sc)) env ISet.empty

(* ---- unification ------------------------------------------------------ *)

let bind_var n t =
  if t = TVar n then IMap.empty
  else if ISet.mem n (ftv t) then
    (* [fun x -> x x] would need x : a and a = a -> b, an infinite type. *)
    raise (Type_error "infinite type: a variable would have to contain itself")
  else IMap.singleton n t

let rec unify t1 t2 : subst =
  match (t1, t2) with
  | TVar n, t | t, TVar n -> bind_var n t
  | TCon a, TCon b when a = b -> IMap.empty
  | TArrow (a1, b1), TArrow (a2, b2) ->
      let s1 = unify a1 a2 in
      let s2 = unify (apply s1 b1) (apply s1 b2) in
      compose s2 s1
  | TApp (c1, as1), TApp (c2, as2)
    when c1 = c2 && List.length as1 = List.length as2 ->
      List.fold_left2
        (fun s a b -> compose (unify (apply s a) (apply s b)) s)
        IMap.empty as1 as2
  | _ ->
      raise
        (Type_error
           (Printf.sprintf "cannot match %s with %s" (show_ty t1) (show_ty t2)))

(* ---- generalize and instantiate ---------------------------------------- *)

let generalize (env : env) t =
  Forall (ISet.elements (ISet.diff (ftv t) (ftv_env env)), t)

let instantiate fresh (Forall (vs, t)) =
  let s = List.fold_left (fun m v -> IMap.add v (fresh ()) m) IMap.empty vs in
  apply s t

(* ---- the algorithm ---------------------------------------------------- *)

let rec infer fresh (env : env) (e : expr) : subst * ty =
  match e with
  | Int _ -> (IMap.empty, t_int)
  | Bool _ -> (IMap.empty, t_bool)
  | Var x -> (
      match SMap.find_opt x env with
      | Some sc -> (IMap.empty, instantiate fresh sc)
      | None -> raise (Type_error ("unbound variable " ^ x)))
  | Lam (x, body) ->
      let tv = fresh () in
      let s1, t1 = infer fresh (SMap.add x (Forall ([], tv)) env) body in
      (s1, TArrow (apply s1 tv, t1))
  | App (f, arg) ->
      let tv = fresh () in
      let s1, t1 = infer fresh env f in
      let s2, t2 = infer fresh (apply_env s1 env) arg in
      let s3 = unify (apply s2 t1) (TArrow (t2, tv)) in
      (compose s3 (compose s2 s1), apply s3 tv)
  | Let (x, e1, e2) ->
      let s1, t1 = infer fresh env e1 in
      let env1 = apply_env s1 env in
      (* The key line: generalize the bound expression's type. *)
      let sc = generalize env1 t1 in
      let s2, t2 = infer fresh (SMap.add x sc env1) e2 in
      (compose s2 s1, t2)
  | Let_rec (x, e1, e2) ->
      let tv = fresh () in
      let s1, t1 = infer fresh (SMap.add x (Forall ([], tv)) env) e1 in
      let s2 = unify (apply s1 tv) t1 in
      let s = compose s2 s1 in
      let env1 = apply_env s env in
      let sc = generalize env1 (apply s t1) in
      let s3, t3 = infer fresh (SMap.add x sc env1) e2 in
      (compose s3 s, t3)
  | If (c, a, b) ->
      let s1, tc = infer fresh env c in
      let s2 = unify tc t_bool in
      let s12 = compose s2 s1 in
      let s3, ta = infer fresh (apply_env s12 env) a in
      let s123 = compose s3 s12 in
      let s4, tb = infer fresh (apply_env s123 env) b in
      let s5 = unify (apply s4 ta) tb in
      let s = compose s5 (compose s4 s123) in
      (s, apply s tb)

(* What the language starts with. *)
let initial_env : env =
  let mono t = Forall ([], t) in
  let a = TVar (-1) in
  let la = TApp ("list", [ a ]) in
  SMap.of_list
    [
      ("+", mono (t_int @-> t_int @-> t_int));
      ("-", mono (t_int @-> t_int @-> t_int));
      ("*", mono (t_int @-> t_int @-> t_int));
      ("<", mono (t_int @-> t_int @-> t_bool));
      ("==", mono (t_int @-> t_int @-> t_bool));
      ("not", mono (t_bool @-> t_bool));
      ("nil", Forall ([ -1 ], la));
      ("cons", Forall ([ -1 ], a @-> la @-> la));
      ("head", Forall ([ -1 ], la @-> a));
      ("tail", Forall ([ -1 ], la @-> la));
      ("isnil", Forall ([ -1 ], la @-> t_bool));
    ]

(* The entry point: the type of a closed program, or the reason it has none. *)
let type_of (e : expr) : (ty, string) result =
  let counter = ref 0 in
  let fresh () =
    incr counter;
    TVar !counter
  in
  try
    let s, t = infer fresh initial_env e in
    Ok (apply s t)
  with Type_error m -> Error m
