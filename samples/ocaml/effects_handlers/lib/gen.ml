(* Effects, step 2: generators.

   Many languages have a [yield] keyword that pauses a function and hands out a
   value.  With effects it is a library function.  [to_seq] takes ANY function
   that calls a callback for each item (like [List.iter] or a tree walk) and
   turns it into a lazy [Seq]: the walk is suspended at each item and only
   resumes when the next one is asked for.

   One catch: a continuation can be resumed only once, so a sequence made this
   way can be consumed only once (wrap it in [Seq.memoize] to reuse it). *)

open Effect
open Effect.Deep

let to_seq (type a) (iter : (a -> unit) -> unit) : a Seq.t =
  let module M = struct
    type _ Effect.t += Yield : a -> unit Effect.t
  end in
  fun () ->
    match_with
      (fun () -> iter (fun x -> perform (M.Yield x)))
      ()
      {
        retc = (fun () -> Seq.Nil);
        exnc = raise;
        effc =
          (fun (type b) (eff : b Effect.t) ->
            match eff with
            | M.Yield x ->
                Some
                  (fun (k : (b, _) continuation) ->
                    Seq.Cons (x, fun () -> continue k ()))
            | _ -> None);
      }

(* A tree, walked by ordinary recursive code with a callback. *)
type 'a tree = Leaf | Node of 'a tree * 'a * 'a tree

let rec iter f = function
  | Leaf -> ()
  | Node (l, x, r) ->
      iter f l;
      f x;
      iter f r

let rec insert x = function
  | Leaf -> Node (Leaf, x, Leaf)
  | Node (l, v, r) as t ->
      if x < v then Node (insert x l, v, r)
      else if x > v then Node (l, v, insert x r)
      else t

(* The first tree item bigger than [n], found WITHOUT walking the rest of the tree. *)
let first_above n tree =
  Seq.find (fun x -> x > n) (to_seq (fun yield -> iter yield tree))

(* Pairs two walks in lock step.  Doing this with plain recursion means
   writing an explicit stack; with generators it is [Seq.zip]. *)
let same_fringe a b =
  Seq.equal ( = ) (to_seq (fun y -> iter y a)) (to_seq (fun y -> iter y b))

(* The Fibonacci numbers, written as a loop with a callback. *)
let fibonacci_seq : int Seq.t =
  to_seq (fun yield ->
      let a = ref 0 and b = ref 1 in
      while true do
        yield !a;
        let t = !a + !b in
        a := !b;
        b := t
      done)
