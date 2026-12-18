(* GADTs: types that know what they hold.

   An ordinary variant for expressions would let you build [Add (Bool true, Int 1)]
   and only discover the mistake when [eval] runs.  A GADT (generalized algebraic
   data type) lets each constructor say what type of expression it produces:
   [Add] only takes int expressions and gives an int expression, [If] needs a bool
   condition and two branches of the SAME type.  The type checker now rejects bad
   trees at compile time, and [eval] returns the right OCaml type with no tags. *)

type _ expr =
  | Int : int -> int expr
  | Bool : bool -> bool expr
  | Add : int expr * int expr -> int expr
  | Mul : int expr * int expr -> int expr
  | Neg : int expr -> int expr
  | Lt : int expr * int expr -> bool expr
  | Eq : int expr * int expr -> bool expr
  | Not : bool expr -> bool expr
  | And : bool expr * bool expr -> bool expr
  | If : bool expr * 'a expr * 'a expr -> 'a expr
  | Pair : 'a expr * 'b expr -> ('a * 'b) expr
  | Fst : ('a * 'b) expr -> 'a expr
  | Snd : ('a * 'b) expr -> 'b expr

(* The [type a.] annotation says "for every a".  It is required for GADT
   functions, because [a] is different in different branches: in the [Int]
   branch the compiler learns a = int, in the [Lt] branch a = bool. *)
let rec eval : type a. a expr -> a = function
  | Int n -> n
  | Bool b -> b
  | Add (x, y) -> eval x + eval y
  | Mul (x, y) -> eval x * eval y
  | Neg x -> -eval x
  | Lt (x, y) -> eval x < eval y
  | Eq (x, y) -> eval x = eval y
  | Not x -> not (eval x)
  | And (x, y) -> eval x && eval y
  | If (c, t, e) -> if eval c then eval t else eval e
  | Pair (x, y) -> (eval x, eval y)
  | Fst p -> fst (eval p)
  | Snd p -> snd (eval p)

let rec to_string : type a. a expr -> string = function
  | Int n -> string_of_int n
  | Bool b -> string_of_bool b
  | Add (x, y) -> Printf.sprintf "(%s + %s)" (to_string x) (to_string y)
  | Mul (x, y) -> Printf.sprintf "(%s * %s)" (to_string x) (to_string y)
  | Neg x -> Printf.sprintf "-%s" (to_string x)
  | Lt (x, y) -> Printf.sprintf "(%s < %s)" (to_string x) (to_string y)
  | Eq (x, y) -> Printf.sprintf "(%s = %s)" (to_string x) (to_string y)
  | Not x -> Printf.sprintf "not %s" (to_string x)
  | And (x, y) -> Printf.sprintf "(%s && %s)" (to_string x) (to_string y)
  | If (c, t, e) ->
      Printf.sprintf "(if %s then %s else %s)" (to_string c) (to_string t)
        (to_string e)
  | Pair (x, y) -> Printf.sprintf "(%s, %s)" (to_string x) (to_string y)
  | Fst p -> Printf.sprintf "fst %s" (to_string p)
  | Snd p -> Printf.sprintf "snd %s" (to_string p)

(* An optimizer that cannot break types: [simplify] returns [a expr] for an
   [a expr], and the compiler proves every rewrite keeps the type. *)
let rec simplify : type a. a expr -> a expr = function
  | Add (x, y) -> (
      match (simplify x, simplify y) with
      | Int 0, e | e, Int 0 -> e
      | Int a, Int b -> Int (a + b)
      | x, y -> Add (x, y))
  | Mul (x, y) -> (
      match (simplify x, simplify y) with
      | Int 1, e | e, Int 1 -> e
      | Int 0, _ | _, Int 0 -> Int 0
      | Int a, Int b -> Int (a * b)
      | x, y -> Mul (x, y))
  | If (c, t, e) -> (
      match simplify c with
      | Bool true -> simplify t
      | Bool false -> simplify e
      | c -> If (c, simplify t, simplify e))
  | Not x -> ( match simplify x with Bool b -> Bool (not b) | x -> Not x)
  | Neg x -> ( match simplify x with Int n -> Int (-n) | x -> Neg x)
  | Fst p -> ( match simplify p with Pair (x, _) -> x | p -> Fst p)
  | Snd p -> ( match simplify p with Pair (_, y) -> y | p -> Snd p)
  (* One line per leftover case: a single or-pattern cannot mix constructors
     of different types, because [a] is a different type in each. *)
  | Int _ as e -> e
  | Bool _ as e -> e
  | Lt _ as e -> e
  | Eq _ as e -> e
  | And _ as e -> e
  | Pair _ as e -> e

let rec size : type a. a expr -> int = function
  | Int _ | Bool _ -> 1
  | Neg x -> 1 + size x
  | Not x -> 1 + size x
  | Fst x -> 1 + size x
  | Snd x -> 1 + size x
  | Add (x, y) -> 1 + size x + size y
  | Mul (x, y) -> 1 + size x + size y
  | Lt (x, y) -> 1 + size x + size y
  | Eq (x, y) -> 1 + size x + size y
  | And (x, y) -> 1 + size x + size y
  | Pair (x, y) -> 1 + size x + size y
  | If (c, t, e) -> 1 + size c + size t + size e

(* ---- From untyped text trees to typed ones ------------------------------ *)

(* Real input arrives untyped: a parser has no idea whether [1 + true] is
   sensible.  So we keep an UNTYPED tree too, and a checker that either
   builds a typed tree or explains why it cannot. *)
type untyped =
  | UInt of int
  | UBool of bool
  | UAdd of untyped * untyped
  | UMul of untyped * untyped
  | ULt of untyped * untyped
  | UEq of untyped * untyped
  | UNot of untyped
  | UIf of untyped * untyped * untyped

(* Runtime witnesses for the types we support. *)
type _ ty = TInt : int ty | TBool : bool ty

(* A proof that two types are the same.  Matching on [Refl] makes the
   compiler believe [a = b] inside that branch. *)
type (_, _) eq = Refl : ('a, 'a) eq

let same_ty : type a b. a ty -> b ty -> (a, b) eq option =
 fun a b ->
  match (a, b) with
  | TInt, TInt -> Some Refl
  | TBool, TBool -> Some Refl
  | _ -> None

let ty_name : type a. a ty -> string = function
  | TInt -> "int"
  | TBool -> "bool"

(* "Some typed expression, I won't say which type": an existential.  The
   checker returns this because it only learns the type by looking. *)
type packed = Pack : 'a ty * 'a expr -> packed

let ( let* ) = Result.bind
let ( >>= ) = Result.bind

let expect : type a. a ty -> packed -> (a expr, string) result =
 fun want (Pack (got, e)) ->
  match same_ty want got with
  | Some Refl -> Ok e
  | None ->
      Error
        (Printf.sprintf "expected %s but found %s" (ty_name want) (ty_name got))

let rec check : untyped -> (packed, string) result = function
  | UInt n -> Ok (Pack (TInt, Int n))
  | UBool b -> Ok (Pack (TBool, Bool b))
  | UAdd (x, y) -> arith (fun a b -> Add (a, b)) x y
  | UMul (x, y) -> arith (fun a b -> Mul (a, b)) x y
  | ULt (x, y) ->
      let* a = check x >>= expect TInt in
      let* b = check y >>= expect TInt in
      Ok (Pack (TBool, Lt (a, b)))
  | UEq (x, y) ->
      let* a = check x >>= expect TInt in
      let* b = check y >>= expect TInt in
      Ok (Pack (TBool, Eq (a, b)))
  | UNot x ->
      let* a = check x >>= expect TBool in
      Ok (Pack (TBool, Not a))
  | UIf (c, t, e) ->
      let* c = check c >>= expect TBool in
      let* (Pack (tt, te)) = check t in
      let* ee = check e >>= expect tt in
      Ok (Pack (tt, If (c, te, ee)))

and arith build x y =
  let* a = check x >>= expect TInt in
  let* b = check y >>= expect TInt in
  Ok (Pack (TInt, build a b))

(* Evaluate a checked tree to a printable answer. *)
let run (u : untyped) : (string, string) result =
  let* (Pack (t, e)) = check u in
  Ok
    (match t with
    | TInt -> string_of_int (eval e)
    | TBool -> string_of_bool (eval e))
