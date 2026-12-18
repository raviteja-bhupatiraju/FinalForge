(* The to-do list's view and handlers (Todo_core has the model and the update).
   Handlers turn events into messages; [dispatch] updates the model and redraws. *)

open Todo_core

(* ---- view ---- *)

let view (self : Unit1_form.t) (m : model) =
  (* The rows are rebuilt; the selection is put back on the same row. *)
  let selected = Ccl.ListBox.item_index self.items_box in
  Ccl.ListBox.set_items self.items_box ~items:(List.map row (visible m));
  if selected >= 0 && selected < Ccl.ListBox.count self.items_box then Ccl.ListBox.set_item_index self.items_box selected;
  Ccl.Label.set_caption self.status_label (summary m);
  (* Only when it differs: setting the text would fire the change event again. *)
  if Ccl.Edit.text self.draft_edit <> m.draft then Ccl.Edit.set_text self.draft_edit m.draft

(* ---- the loop ---- *)

let model = ref init

let dispatch self msg =
  model := update msg !model;
  view self !model

(** The id of the item on the selected row, if any: rows are a filtered view of the items. *)
let selected_id (self : Unit1_form.t) =
  List.nth_opt (visible !model) (Ccl.ListBox.item_index self.items_box) |> Option.map (fun i -> i.id)

(* ---- handlers ---- *)

let draft_edit_change (self : Unit1_form.t) (sender : Ccl.Edit.t) = dispatch self (Draft_changed (Ccl.Edit.text sender))

let () = Unit1_form.on "DraftEditChange" (fun self ev -> draft_edit_change self (Ccl.Edit.of_component (Ccl.Event.sender ev)))

let add_button_click (self : Unit1_form.t) (_sender : Ccl.Button.t) = dispatch self Add

let () = Unit1_form.on "AddButtonClick" (fun self ev -> add_button_click self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let toggle_button_click (self : Unit1_form.t) (_sender : Ccl.Button.t) = selected_id self |> Option.iter (fun id -> dispatch self (Toggle id))

let () = Unit1_form.on "ToggleButtonClick" (fun self ev -> toggle_button_click self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let remove_button_click (self : Unit1_form.t) (_sender : Ccl.Button.t) = selected_id self |> Option.iter (fun id -> dispatch self (Remove id))

let () = Unit1_form.on "RemoveButtonClick" (fun self ev -> remove_button_click self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let clear_button_click (self : Unit1_form.t) (_sender : Ccl.Button.t) = dispatch self Clear_completed

let () = Unit1_form.on "ClearButtonClick" (fun self ev -> clear_button_click self (Ccl.Button.of_component (Ccl.Event.sender ev)))

let filter_group_click (self : Unit1_form.t) (sender : Ccl.RadioGroup.t) = dispatch self (Set_filter (filter_of_index (Ccl.RadioGroup.item_index sender)))

let () = Unit1_form.on "FilterGroupClick" (fun self ev -> filter_group_click self (Ccl.RadioGroup.of_component (Ccl.Event.sender ev)))

(* rust-studio: the form's create, linking this unit before the form exists (keep it last) *)
let create app =
  let self = Unit1_form.create app in
  view self !model;
  self
