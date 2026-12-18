(* The counter's model and its update function: pure OCaml, no window, so dune test can check it.

   This is the Elm architecture (model, view, update):
   - the model is an immutable record: one value holds everything the screen shows;
   - a message (a variant) says what happened;
   - [update] is a pure function from a message and the old model to the new model;
   - the view (bin/unit1.ml) turns a model into control properties. *)

type model = {
  count : int;
  step : int;
  history : int list;  (** the values the counter had, newest first *)
}

type msg =
  | Increment
  | Decrement
  | Reset
  | Set_step of int

let init = { count = 0; step = 1; history = [] }

let update msg m =
  match msg with
  | Increment -> { m with count = m.count + m.step; history = m.count :: m.history }
  | Decrement -> { m with count = m.count - m.step; history = m.count :: m.history }
  | Reset -> { init with step = m.step }
  | Set_step n -> { m with step = max 1 n }

(** The line under the number: what the history says. *)
let describe m =
  match m.history with
  | [] -> "No changes yet"
  | last :: _ as h ->
      let n = List.length h in
      Printf.sprintf "%d change%s, the last one from %d" n (if n = 1 then "" else "s") last

(** [Undo] is not a message: the history is the model, so going back is a fold's worth of data. *)
let values_seen m = List.rev (m.count :: m.history)
