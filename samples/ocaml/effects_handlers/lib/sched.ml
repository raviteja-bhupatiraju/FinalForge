(* Effects, step 3: a cooperative scheduler.

   Operating systems interleave programs by pausing them.  With effects we can
   build that in 25 lines.  A task calls [yield ()] to say "let someone else
   run", or [fork f] to start another task.  The handler keeps a queue of
   paused tasks (each one is a captured continuation: "the rest of this
   function") and always runs the next one. *)

open Effect
open Effect.Deep

type _ Effect.t +=
  | Yield : unit Effect.t
  | Fork : (unit -> unit) -> unit Effect.t

let yield () = perform Yield
let fork f = perform (Fork f)

let run (main : unit -> unit) : unit =
  let queue : (unit -> unit) Queue.t = Queue.create () in
  let next () = if not (Queue.is_empty queue) then (Queue.pop queue) () in
  let rec spawn f =
    match_with f ()
      {
        retc = (fun () -> next ()) (* this task finished: run another *);
        exnc = raise;
        effc =
          (fun (type a) (eff : a Effect.t) ->
            match eff with
            | Yield ->
                Some
                  (fun (k : (a, _) continuation) ->
                    Queue.push (fun () -> continue k ()) queue;
                    next ())
            | Fork g ->
                Some
                  (fun (k : (a, _) continuation) ->
                    Queue.push (fun () -> continue k ()) queue;
                    spawn g)
            | _ -> None);
      }
  in
  spawn main

(* Three workers that each do [steps] pieces of work, yielding between them.
   The log shows the interleaving: round robin. *)
let demo ?(log = print_endline) workers =
  run (fun () ->
      List.iter
        (fun (name, steps) ->
          fork (fun () ->
              for i = 1 to steps do
                log (Printf.sprintf "%-8s step %d of %d" name i steps);
                yield ()
              done;
              log (name ^ " is done")))
        workers)
