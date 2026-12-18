(* Parallelism with OCaml 5 domains.

   A DOMAIN is a real parallel thread of execution: it runs on its own core at
   the same time as the others.  Writing parallel code well comes down to one
   rule, which functional programming makes easy:

       don't share things that change.

   Pure functions over immutable data can run on any core in any order and give
   the same answer.  The pattern is MAP-REDUCE:
     map     split the work into chunks; each chunk produces a result alone
     reduce  combine the chunk results with an associative operation

   [domainslib] provides a pool of domains and tasks to put work on them. *)

module T = Domainslib.Task

(* Total domains used, including the main one. *)
let default_domains () = max 1 (min 8 (Domain.recommended_domain_count ()))

(* Run [f pool] with a pool of [domains] workers; always tear the pool down. *)
let with_pool ?(domains = default_domains ()) f =
  let pool = T.setup_pool ~num_domains:(domains - 1) () in
  Fun.protect
    ~finally:(fun () -> T.teardown_pool pool)
    (fun () -> T.run pool (fun () -> f pool))

(* ---- 1. Counting primes: parallel_for_reduce --------------------------- *)

let is_prime n =
  n >= 2
  &&
  let rec go d = d * d > n || (n mod d <> 0 && go (d + 1)) in
  go 2

let count_primes_seq limit =
  let n = ref 0 in
  for i = 2 to limit do
    if is_prime i then incr n
  done;
  !n

(* Same answer, split over the pool.  [body] maps a number to 0 or 1;
   [( + )] reduces.  Addition is associative, so any grouping works. *)
let count_primes_par pool limit =
  T.parallel_for_reduce pool ( + ) 0 ~start:2 ~finish:limit ~body:(fun i ->
      if is_prime i then 1 else 0)

(* ---- 2. Word counts: map chunks, merge maps ---------------------------- *)

module SMap = Map.Make (String)

let vocabulary =
  [|
    "tea";
    "coffee";
    "honey";
    "olive";
    "oil";
    "fresh";
    "organic";
    "fair";
    "trade";
    "roast";
    "green";
    "wild";
    "flower";
    "lovely";
    "slow";
    "fast";
    "delivery";
    "package";
    "harbor";
    "foods";
  |]

(* Lines of made-up customer reviews.  Each line has its OWN random state,
   built from (seed, line number), so a line is the same wherever and in
   whatever order it is made.  A shared random generator would be a data race
   and would also make results depend on timing. *)
let make_line seed i =
  let st = Random.State.make [| seed; i |] in
  String.concat " "
    (List.init
       (6 + Random.State.int st 6)
       (fun _ -> vocabulary.(Random.State.int st (Array.length vocabulary))))

let make_corpus ~seed n = Array.init n (make_line seed)

let add_words m line =
  String.split_on_char ' ' line
  |> List.fold_left
       (fun m w ->
         SMap.update w (function None -> Some 1 | Some n -> Some (n + 1)) m)
       m

(* The reduce step: add the counts of two maps. *)
let merge a b = SMap.union (fun _ x y -> Some (x + y)) a b
let word_count_seq lines = Array.fold_left add_words SMap.empty lines

let word_count_par pool ?(chunks = 16) lines =
  let n = Array.length lines in
  let size = max 1 ((n + chunks - 1) / chunks) in
  let tasks =
    List.init chunks (fun c ->
        (* MAP: each task counts its own slice into its OWN map. *)
        T.async pool (fun () ->
            let m = ref SMap.empty in
            for i = c * size to min n ((c + 1) * size) - 1 do
              m := add_words !m lines.(i)
            done;
            !m))
  in
  (* REDUCE: merge the partial maps. *)
  List.fold_left (fun acc t -> merge acc (T.await pool t)) SMap.empty tasks

let top n m =
  SMap.bindings m
  |> List.sort (fun (_, a) (_, b) -> compare b a)
  |> List.filteri (fun i _ -> i < n)

(* ---- 3. Monte Carlo pi: deterministic randomness ------------------------ *)

(* Throw darts at a square; the share that lands in the quarter circle is pi/4.
   Each CHUNK has its own seeded generator, so the answer depends on the
   number of chunks, never on how many cores ran them. *)
let estimate_pi pool ?(chunks = 32) samples =
  let per = samples / chunks in
  let hits =
    T.parallel_for_reduce pool ( + ) 0 ~start:0 ~finish:(chunks - 1)
      ~chunk_size:1 ~body:(fun c ->
        let st = Random.State.make [| 42; c |] in
        let h = ref 0 in
        for _ = 1 to per do
          let x = Random.State.float st 1. and y = Random.State.float st 1. in
          if (x *. x) +. (y *. y) <= 1. then incr h
        done;
        !h)
  in
  4. *. float_of_int hits /. float_of_int (per * chunks)

(* ---- 4. Sharing safely: Atomic and Mutex -------------------------------- *)

(* [incr] on a plain [ref] from several domains loses updates (read, add,
   write can interleave).  An [Atomic] does the whole step indivisibly. *)
let count_with_atomic ~domains ~per_domain =
  let c = Atomic.make 0 in
  let work () =
    for _ = 1 to per_domain do
      Atomic.incr c
    done
  in
  List.init domains (fun _ -> Domain.spawn work) |> List.iter Domain.join;
  Atomic.get c

let count_with_mutex ~domains ~per_domain =
  let c = ref 0 and m = Mutex.create () in
  let work () =
    for _ = 1 to per_domain do
      Mutex.lock m;
      incr c;
      Mutex.unlock m
    done
  in
  List.init domains (fun _ -> Domain.spawn work) |> List.iter Domain.join;
  !c

(* ---- timing -------------------------------------------------------------- *)

let time f =
  let t0 = Unix.gettimeofday () in
  let r = f () in
  (r, Unix.gettimeofday () -. t0)
