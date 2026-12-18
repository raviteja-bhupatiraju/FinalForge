(* Effects, step 4: async/await.

   [async f] starts [f] as a concurrent task and returns a PROMISE at once.
   [await p] pauses the caller until the promise is filled.  [sleep d] pauses
   for [d] time units.  This is the shape of JavaScript's async/await, Lwt and
   Eio, and it is a few effects and one handler.

   Time here is VIRTUAL: the event loop jumps straight to the next timer, so the
   examples run instantly and the output is the same every run. *)

open Effect
open Effect.Deep

type 'a state =
  | Pending of (('a, exn) result -> unit) list
  | Resolved of 'a
  | Failed of exn

type 'a promise = 'a state ref

type _ Effect.t +=
  | Async : (unit -> 'a) -> 'a promise Effect.t
  | Await : 'a promise -> 'a Effect.t
  | Sleep : int -> unit Effect.t
  | Now : int Effect.t

let async f = perform (Async f)
let await p = perform (Await p)
let sleep d = perform (Sleep d)
let now () = perform Now

let run (main : unit -> 'a) : 'a =
  let ready : (unit -> unit) Queue.t = Queue.create () in
  let timers : (int * (unit -> unit)) list ref = ref [] in
  let clock = ref 0 in
  let add_timer at th =
    (* keep the list sorted by time; equal times keep their order *)
    let rec ins = function
      | [] -> [ (at, th) ]
      | ((t, _) as x) :: rest when t <= at -> x :: ins rest
      | l -> (at, th) :: l
    in
    timers := ins !timers
  in
  (* [type a.] makes [settle] work for promises of any type. *)
  let settle : type a. a promise -> (a, exn) result -> unit =
   fun p r ->
    match !p with
    | Pending waiters ->
        (p := match r with Ok v -> Resolved v | Error e -> Failed e);
        List.iter (fun w -> Queue.push (fun () -> w r) ready) (List.rev waiters)
    | Resolved _ | Failed _ -> ()
  in
  let rec fork : type a. a promise -> (unit -> a) -> unit =
   fun p f ->
    match_with f ()
      {
        retc = (fun v -> settle p (Ok v));
        exnc = (fun e -> settle p (Error e));
        effc =
          (fun (type b) (eff : b Effect.t) ->
            match eff with
            | Async g ->
                Some
                  (fun (k : (b, _) continuation) ->
                    let p' = ref (Pending []) in
                    Queue.push (fun () -> fork p' g) ready;
                    continue k p')
            | Await p' ->
                Some
                  (fun (k : (b, _) continuation) ->
                    match !p' with
                    | Resolved v -> continue k v
                    | Failed e -> discontinue k e
                    | Pending ws ->
                        p' :=
                          Pending
                            ((function
                             | Ok v -> continue k v
                             | Error e -> discontinue k e)
                            :: ws))
            | Sleep d ->
                Some
                  (fun (k : (b, _) continuation) ->
                    add_timer (!clock + d) (fun () -> continue k ()))
            | Now -> Some (fun (k : (b, _) continuation) -> continue k !clock)
            | _ -> None);
      }
  in
  let rec loop () =
    match Queue.take_opt ready with
    | Some th ->
        th ();
        loop ()
    | None -> (
        match !timers with
        | [] -> ()
        | (t, th) :: rest ->
            timers := rest;
            clock := max !clock t;
            th ();
            loop ())
  in
  let main_p = ref (Pending []) in
  fork main_p main;
  loop ();
  match !main_p with
  | Resolved v -> v
  | Failed e -> raise e
  | Pending _ ->
      failwith "deadlock: main is waiting for something that never happens"

(* ---- an example: ask three warehouses at once ---------------------------- *)

(* Pretend network calls: each takes a different time to answer. *)
let fetch_stock ~log name delay count () =
  log (Printf.sprintf "[t=%2d] asking %s..." (now ()) name);
  sleep delay;
  log (Printf.sprintf "[t=%2d] %s answered: %d" (now ()) name count);
  count

let stock_report ?(log = print_endline) () =
  run (fun () ->
      (* Start all three requests; none has finished yet. *)
      let tea = async (fetch_stock ~log "tea warehouse" 30 120) in
      let coffee = async (fetch_stock ~log "coffee warehouse" 10 45) in
      let oil = async (fetch_stock ~log "oil warehouse" 20 8) in
      (* Now wait for them.  Total time is the SLOWEST, not the sum. *)
      let total = await tea + await coffee + await oil in
      log (Printf.sprintf "[t=%2d] total stock: %d" (now ()) total);
      total)
