(* Ccl.Event: what an event handler gets. *)

type t = App.event = { sender : App.component; args : App.args }

(** The component the event is in. *)
let sender (e : t) = e.sender

(** The form the sender is on. *)
let form (e : t) = App.form_of e.sender

(** The arguments, untyped; the generated Ccl.Args.* modules type them. *)
let args (e : t) = e.args
