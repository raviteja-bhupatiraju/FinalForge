(* Functions are values.

   In OCaml a function can be passed around, returned, stored in a list, and
   partly applied.  This file walks through the ideas in four steps:
     1. currying and partial application
     2. folds, the one loop behind List.map, List.filter, List.rev, ...
     3. lazy streams with [Seq]: infinite lists that compute only what you ask for
     4. memoization: a higher-order function that adds a cache to any function *)

(* ---- 1. Currying -------------------------------------------------------- *)

(* [add 2 3] looks like a two-argument call, but [add] really takes ONE
   argument and returns a function that takes the next.  Writing
   [let add x y = ...] is shorthand for [let add = fun x -> fun y -> ...]. *)
let add x y = x + y

(* So giving only the first argument is fine: you get a function back.  This
   is "partial application", and it replaces a lot of small lambdas. *)
let add5 = add 5
let scale factor x = factor * x
let double = scale 2

(* Two small combinators.  [f >> g] means "first f, then g". *)
let ( >> ) f g x = g (f x)
let flip f a b = f b a
let curry f a b = f (a, b)
let uncurry f (a, b) = f a b

(* A function that takes a function and returns one: apply [f] [n] times. *)
let rec repeat n f = if n <= 0 then Fun.id else f >> repeat (n - 1) f

(* ---- 2. Folds ----------------------------------------------------------- *)

(* [List.fold_left f init xs] walks the list once, carrying an accumulator.
   Almost every list function is a fold in disguise.  Here are four. *)
let sum = List.fold_left ( + ) 0
let length xs = List.fold_left (fun n _ -> n + 1) 0 xs
let rev xs = List.fold_left (fun acc x -> x :: acc) [] xs

(* [fold_right] goes from the other end, which is what lets it rebuild a
   list in the original order. *)
let map f xs = List.fold_right (fun x acc -> f x :: acc) xs []

let filter p xs =
  List.fold_right (fun x acc -> if p x then x :: acc else acc) xs []

(* A fold into a [Map] groups things by key. *)
module SMap = Map.Make (String)

type sale = { product : string; units : int; cents : int }

let sales =
  [
    { product = "Green tea"; units = 4; cents = 650 };
    { product = "Dark roast"; units = 2; cents = 1125 };
    { product = "Olive oil"; units = 1; cents = 1490 };
    { product = "Green tea"; units = 6; cents = 650 };
    { product = "Wildflower honey"; units = 3; cents = 899 };
    { product = "Dark roast"; units = 5; cents = 1125 };
    { product = "Olive oil"; units = 2; cents = 1490 };
  ]

(* Revenue per product: for each sale, add to that product's running total. *)
let revenue_by_product sales =
  List.fold_left
    (fun m s ->
      SMap.update s.product
        (function
          | None -> Some (s.units * s.cents)
          | Some t -> Some (t + (s.units * s.cents)))
        m)
    SMap.empty sales

(* The pipe operator [x |> f] is just [f x], written so data flows left to
   right.  A pipeline reads like a recipe. *)
let top_products n sales =
  sales |> revenue_by_product |> SMap.bindings
  |> List.sort (fun (_, a) (_, b) -> compare b a)
  |> List.filteri (fun i _ -> i < n)

(* ---- 3. Lazy streams ---------------------------------------------------- *)

(* A [Seq.t] is a list whose tail is computed on demand, so it can be
   infinite.  Nothing runs until something consumes elements. *)
let naturals = Seq.ints 0

(* The sieve of Eratosthenes, lazily: keep the first number as a prime and
   filter its multiples out of the rest.  The result is ALL the primes. *)
let rec sieve (s : int Seq.t) : int Seq.t =
 fun () ->
  match s () with
  | Seq.Nil -> Seq.Nil
  | Seq.Cons (p, rest) ->
      Seq.Cons (p, sieve (Seq.filter (fun n -> n mod p <> 0) rest))

let primes = sieve (Seq.ints 2)

(* [Seq.unfold] builds a stream from a seed: give the next element and next seed. *)
let fibonacci = Seq.unfold (fun (a, b) -> Some (a, (b, a + b))) (0, 1)

(* The Collatz sequence: halve if even, else triple and add one.  It always
   seems to reach 1, but nobody has proved it. *)
let collatz n =
  Seq.unfold
    (function
      | 0 -> None
      | 1 -> Some (1, 0)
      | k -> Some (k, if k mod 2 = 0 then k / 2 else (3 * k) + 1))
    n

let collatz_length n = Seq.length (collatz n)

(* Which start below [limit] has the longest sequence?  Streams plus a fold. *)
let longest_collatz limit =
  Seq.ints 1
  |> Seq.take (limit - 1)
  |> Seq.map (fun n -> (n, collatz_length n))
  |> Seq.fold_left
       (fun (bn, bl) (n, l) -> if l > bl then (n, l) else (bn, bl))
       (1, 1)

(* ---- 4. Memoization ----------------------------------------------------- *)

(* [memoize f] returns a function that remembers its answers.  It only works
   for functions that always return the same output for the same input; that
   is precisely why pure functions are handy. *)
let memoize f =
  let cache = Hashtbl.create 64 in
  fun x ->
    match Hashtbl.find_opt cache x with
    | Some y -> y
    | None ->
        let y = f x in
        Hashtbl.add cache x y;
        y

(* A recursive function would call itself, bypassing the cache.  The trick is
   "open recursion": write the function so that it takes ITSELF as an extra
   argument, then tie the knot through the memoizing wrapper. *)
let memo_fix f =
  let cache = Hashtbl.create 64 in
  let rec self x =
    match Hashtbl.find_opt cache x with
    | Some y -> y
    | None ->
        let y = f self x in
        Hashtbl.replace cache x y;
        y
  in
  self

let calls = ref 0

let fib_slow =
  let rec fib n =
    incr calls;
    if n < 2 then n else fib (n - 1) + fib (n - 2)
  in
  fib

let fib_fast =
  memo_fix (fun self n ->
      incr calls;
      if n < 2 then n else self (n - 1) + self (n - 2))
