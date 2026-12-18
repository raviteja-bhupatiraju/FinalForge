(* The counter's view and handlers (Counter_core has the model and the update).

   Nothing here decides anything: a handler turns an event into a message, [dispatch] runs
   the pure update and [view] makes the controls show the new model.  The model lives in
   one mutable cell; everything else is immutable. *)

open Counter_core

(* ---- view: the model in, control properties out ---- *)

let view (self : Unit1_form.t) (m : model) =
  Ccl.Label.set_caption self.count_label (string_of_int m.count);
  Ccl.Label.set_caption self.history_label (describe m)

(* ---- the loop ---- *)

let model = ref init

let dispatch self msg =
  model := update msg !model;
  view self !model

(* ---- handlers: events become messages ---- *)

let plus_button_click (self : Unit1_form.t) (_sender : Ccl.Button.t) = dispatch self Increment

let () = Unit1_form.on "PlusButtonClick" (fun self ev -> plus_button_click self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let minus_button_click (self : Unit1_form.t) (_sender : Ccl.Button.t) = dispatch self Decrement

let () = Unit1_form.on "MinusButtonClick" (fun self ev -> minus_button_click self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let reset_button_click (self : Unit1_form.t) (_sender : Ccl.Button.t) = dispatch self Reset

let () = Unit1_form.on "ResetButtonClick" (fun self ev -> reset_button_click self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let step_edit_change (self : Unit1_form.t) (sender : Ccl.SpinEdit.t) = dispatch self (Set_step (Ccl.SpinEdit.value sender))

let () = Unit1_form.on "StepEditChange" (fun self ev -> step_edit_change self (Ccl.SpinEdit.of_component (Ccl.Event.sender ev)))

(* rust-studio: the form's create, linking this unit before the form exists (keep it last) *)
let create app =
  let self = Unit1_form.create app in
  view self !model;
  self
