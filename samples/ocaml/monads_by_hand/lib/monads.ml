(* Monads without the mystery.

   A monad is a pattern for chaining steps that carry something EXTRA along
   with their result: a changing state, a read-only setting, a growing log.
   Two functions are all it takes:

     return : 'a -> 'a t                       wrap a plain value
     bind   : 'a t -> ('a -> 'b t) -> 'b t     "and then": run, hand the result on

   OCaml's [let*] is just [bind] with nicer clothes:

     let* x = m in f x      means      bind m (fun x -> f x)

   You already used it for [option] and [result].  Here are three more. *)

module type MONAD = sig
  type 'a t

  val return : 'a -> 'a t
  val bind : 'a t -> ('a -> 'b t) -> 'b t
end

(* Given ANY monad, these helpers come for free.  A functor writes them once. *)
module Syntax (M : MONAD) = struct
  let ( let* ) = M.bind
  let ( let+ ) m f = M.bind m (fun x -> M.return (f x))

  (* [and+] lets independent steps be written side by side. *)
  let ( and+ ) a b = M.bind a (fun x -> M.bind b (fun y -> M.return (x, y)))

  (* Run [f] over a list, collecting results, threading the extra along. *)
  let rec map_m f = function
    | [] -> M.return []
    | x :: xs ->
        let* y = f x in
        let+ ys = map_m f xs in
        y :: ys

  (* Like [List.fold_left] but with a step that has effects. *)
  let rec fold_m f acc = function
    | [] -> M.return acc
    | x :: xs ->
        let* acc = f acc x in
        fold_m f acc xs
end

(* ---- State: a value that changes as you go ------------------------------ *)

(* A computation that takes a state and gives back an answer AND a new state.
   Nothing is mutated: the state is passed along, like a baton. *)
module State (S : sig
  type t
end) =
struct
  module M = struct
    type 'a t = S.t -> 'a * S.t

    let return x s = (x, s)

    let bind m f s =
      let a, s' = m s in
      f a s'
  end

  include M
  include Syntax (M)

  let get : S.t t = fun s -> (s, s)
  let put s : unit t = fun _ -> ((), s)
  let modify f : unit t = fun s -> ((), f s)
  let run (m : 'a t) (s : S.t) = m s
  let eval m s = fst (m s)
end

(* ---- Reader: a setting everyone can see --------------------------------- *)

(* A computation that needs an environment (configuration) to run.  Instead
   of passing [config] through every function, the monad does it. *)
module Reader (E : sig
  type t
end) =
struct
  module M = struct
    type 'a t = E.t -> 'a

    let return x _ = x
    let bind m f e = f (m e) e
  end

  include M
  include Syntax (M)

  let ask : E.t t = fun e -> e
  let asks f : 'a t = fun e -> f e

  (* Run a sub-computation with a modified environment. *)
  let local f (m : 'a t) : 'a t = fun e -> m (f e)
  let run (m : 'a t) e = m e
end

(* ---- Writer: a log that grows -------------------------------------------- *)

module Writer (W : sig
  type t

  val empty : t
  val append : t -> t -> t
end) =
struct
  module M = struct
    type 'a t = 'a * W.t

    let return x = (x, W.empty)

    let bind (a, w1) f =
      let b, w2 = f a in
      (b, W.append w1 w2)
  end

  include M
  include Syntax (M)

  let tell w : unit t = ((), w)
  let run (m : 'a t) = m
end

(* ======================================================================== *)
(* Using them                                                                *)
(* ======================================================================== *)

(* ---- 1. State: number the nodes of a tree ------------------------------- *)

type 'a tree = Leaf | Node of 'a tree * 'a * 'a tree

module Counter = State (struct
  type t = int
end)

(* Without State you must thread a counter through every recursive call by
   hand, and it is easy to get wrong.  With it, the code reads like the
   imperative version. *)
let fresh : int Counter.t =
  let open Counter in
  let* n = get in
  let+ () = put (n + 1) in
  n

let rec label : 'a tree -> (int * 'a) tree Counter.t =
  let open Counter in
  function
  | Leaf -> return Leaf
  | Node (l, x, r) ->
      let* l' = label l in
      let* n = fresh in
      let+ r' = label r in
      Node (l', (n, x), r')

let rec to_list = function
  | Leaf -> []
  | Node (l, x, r) -> to_list l @ (x :: to_list r)

(* A reverse-Polish calculator: the state is the stack. *)
module Stack_machine = State (struct
  type t = int list
end)

let push x = Stack_machine.modify (fun st -> x :: st)

let binary f =
  let open Stack_machine in
  let* st = get in
  match st with
  | b :: a :: rest -> put (f a b :: rest)
  | _ ->
      put st (* too few operands: ignore, the tests show how to improve this *)

let rpn (program : string) : int option =
  let open Stack_machine in
  let step () = function
    | "+" -> binary ( + )
    | "-" -> binary ( - )
    | "*" -> binary ( * )
    | tok -> (
        match int_of_string_opt tok with Some n -> push n | None -> return ())
  in
  let m =
    fold_m step () (String.split_on_char ' ' program |> List.filter (( <> ) ""))
  in
  match run m [] with (), [ result ] -> Some result | _ -> None

(* ---- 2. Reader: pricing with a configuration ---------------------------- *)

type config = { tax_percent : int; currency : string; member : bool }

module Pricing = Reader (struct
  type t = config
end)

let discounted cents =
  let open Pricing in
  let+ cfg = ask in
  if cfg.member then cents * 90 / 100 else cents

let with_tax cents =
  let open Pricing in
  let+ cfg = ask in
  cents + (cents * cfg.tax_percent / 100)

let money cents =
  let open Pricing in
  let+ cfg = ask in
  Printf.sprintf "%s %d.%02d" cfg.currency (cents / 100) (cents mod 100)

(* Nothing here mentions [config] except where it is READ.  Adding a new
   setting later does not change the signatures of the steps in between. *)
let invoice_line price =
  let open Pricing in
  let* d = discounted price in
  let* t = with_tax d in
  money t

let invoice prices =
  let open Pricing in
  map_m invoice_line prices

(* ---- 3. Writer: explain your work ---------------------------------------- *)

module Log = Writer (struct
  type t = string list

  let empty = []
  let append = ( @ )
end)

(* Euclid's algorithm that also tells you every step. *)
let rec gcd a b : int Log.t =
  let open Log in
  if b = 0 then
    let+ () = tell [ Printf.sprintf "%d is the answer" a ] in
    a
  else
    let* () = tell [ Printf.sprintf "gcd %d %d = gcd %d %d" a b b (a mod b) ] in
    gcd b (a mod b)

(* The Collatz journey with its log, and the same total length two ways. *)
let rec collatz n : int Log.t =
  let open Log in
  if n = 1 then return 0
  else
    let next = if n mod 2 = 0 then n / 2 else (3 * n) + 1 in
    let* () = tell [ Printf.sprintf "%d -> %d" n next ] in
    let+ steps = collatz next in
    steps + 1
