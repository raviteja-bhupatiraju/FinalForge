(* Created by Final Forge: the program and its forms (the project file,
   Delphi's .dpr).  Final Forge keeps the lists between its `rust-studio:`
   lines; the rest is yours. *)

(* rust-studio: modules *)
(* unit1.ml *)
(* rust-studio: end of modules *)

let () =
  (* Only the classes the forms use are registered, and so linked in. *)
  let app = Ccl.App.create () in
  (* rust-studio: units *)
  Unit1_form.register_classes app; (* unit1.ml *)
  (* rust-studio: forms (created at start-up; the first form is the main form) *)
  ignore (Unit1.create app); (* unit1.ml *)
  (* rust-studio: end *)
  Ccl.App.run app
