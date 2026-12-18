(* Event handlers of the control gallery (unit1.rfm): one form that shows the CCL controls, page by page.

   Final Forge adds a function here when you double-click an event; the rest of the file is yours.  The form's
   components are in unit1_form.ml, which Final Forge keeps in step with the designer: [self.memo1] is the memo.

   How to read this file.  Every control and its starting state is in unit1.rfm (open it in the designer, or press
   Alt+F12 for its text).  A handler is a function that gets the form's controls ([self]) and, when it wants them, the
   control that fired the event (the sender) and the event's arguments.  The line after it,

     let () = Unit1_form.on "GreetButtonClick" (fun self ev -> greet_button_click self)

   connects it to the method the form names ([OnClick = GreetButtonClick]).  Each control has a module
   ([Ccl.Edit.text], [Ccl.Label.set_caption]): a getter and a setter per property, a function per method.  The
   sections below follow the pages of the form, left to right. *)

open Gallery_core

(* ------------------------------------------------------------------------------------------------------------ *)
(* Helpers                                                                                                      *)
(* ------------------------------------------------------------------------------------------------------------ *)

(* Writes to the status bar (the one at the bottom of the window). *)
let status (self : Unit1_form.t) text = Ccl.StatusBar.set_simple_text self.status_bar1 text

(* Writes a line to the log on the Menus page. *)
let log_line (self : Unit1_form.t) line = Ccl.Memo.append self.log_memo ~line

(* Shows the answer of a dialog on the Dialogs page, and in the status bar. *)
let answer (self : Unit1_form.t) text =
  Ccl.Label.set_caption self.dialog_result text;
  status self text

(* Runs [act] when a dialog's [execute] said OK. *)
let if_ok ask act = if ask () then act ()

(* The text the Standard page's memo starts with (and [reset_memo_item_click] puts back). *)
let memo_lines =
  [ "A memo holds several lines of plain text.";
    "Right-click it for its pop-up menu.";
    "The check box above turns word wrapping on and off: a long line like this one then wraps at the edge of the memo, or runs on past it." ]

(* ------------------------------------------------------------------------------------------------------------ *)
(* The window: pages, main menu and tool bar                                                                    *)
(* ------------------------------------------------------------------------------------------------------------ *)

(* The page control changed its page: say which one. *)
let pages_change (self : Unit1_form.t) = status self (Printf.sprintf "Page %d of the gallery" (Ccl.PageControl.active_page_index self.pages + 1))

let () = Unit1_form.on "PagesChange" (fun self _ -> pages_change self)

(* The View menu: pages are picked by index. *)
let show_page (self : Unit1_form.t) index = ignore (Ccl.PageControl.select_page_index self.pages ~index)

let view_standard_item_click self = show_page self 0

let () = Unit1_form.on "ViewStandardItemClick" (fun self _ -> view_standard_item_click self)

let view_dashboard_item_click self = show_page self 8

let () = Unit1_form.on "ViewDashboardItemClick" (fun self _ -> view_dashboard_item_click self)

let view_graphics_item_click self = show_page self 7

let () = Unit1_form.on "ViewGraphicsItemClick" (fun self _ -> view_graphics_item_click self)

(* The button on the Menus page. *)
let page_button_click self = show_page self 6

let () = Unit1_form.on "PageButtonClick" (fun self _ -> page_button_click self)

(* File > Exit closes the main form, which ends the program. *)
let exit_item_click (self : Unit1_form.t) = ignore (Ccl.Form.close self.form)

let () = Unit1_form.on "ExitItemClick" (fun self _ -> exit_item_click self)

(* Help > About (the tool bar's About button too): a task dialog. *)
let about_item_click (self : Unit1_form.t) =
  Ccl.TaskDialog.set_title self.task_dialog1 "About the gallery";
  Ccl.TaskDialog.set_text self.task_dialog1 "Every control of this window is in unit1.rfm; the handlers are in unit1.ml.";
  if_ok (fun () -> Ccl.TaskDialog.execute self.task_dialog1) (fun () -> status self "About closed")

let () = Unit1_form.on "AboutItemClick" (fun self _ -> about_item_click self)

(* ------------------------------------------------------------------------------------------------------------ *)
(* Page 1, Standard: labels, buttons, choices, panels, shapes, memo, lists                                      *)
(* ------------------------------------------------------------------------------------------------------------ *)

(* Greets the name in the edit. *)
let greet_button_click (self : Unit1_form.t) =
  let name = Ccl.Edit.text self.name_edit in
  Ccl.Label.set_caption self.greet_label (Printf.sprintf "Hello, %s!" (if name = "" then "stranger" else name))

let () = Unit1_form.on "GreetButtonClick" (fun self _ -> greet_button_click self)

(* Both BitBtns share this handler; the sender tells which was pressed. *)
let bit_btn_click (self : Unit1_form.t) (sender : Ccl.BitBtn.t) = status self (Printf.sprintf "Pressed the %s button" (Ccl.BitBtn.caption sender))

let () = Unit1_form.on "BitBtnClick" (fun self ev -> bit_btn_click self (Ccl.BitBtn.of_component (Ccl.Event.sender ev)))

let speed_button_click self = status self "The speed button was pressed"

let () = Unit1_form.on "SpeedButtonClick" (fun self _ -> speed_button_click self)

let toggle_box_click (self : Unit1_form.t) (sender : Ccl.ToggleBox.t) =
  status self (if Ccl.ToggleBox.checked sender then "The toggle box is down" else "The toggle box is up")

let () = Unit1_form.on "ToggleBoxClick" (fun self ev -> toggle_box_click self (Ccl.ToggleBox.of_component (Ccl.Event.sender ev)))

(* The check box wraps or unwraps the memo's lines. *)
let wrap_check_click (self : Unit1_form.t) (sender : Ccl.CheckBox.t) = Ccl.Memo.set_word_wrap self.memo1 (Ccl.CheckBox.checked sender)

let () = Unit1_form.on "WrapCheckClick" (fun self ev -> wrap_check_click self (Ccl.CheckBox.of_component (Ccl.Event.sender ev)))

let tri_state_check_click (self : Unit1_form.t) (sender : Ccl.CheckBox.t) =
  let state = match Ccl.CheckBox.state sender with Ccl.CheckBox.CbUnchecked -> "unchecked" | CbChecked -> "checked" | CbGrayed -> "grayed" in
  status self ("Three-state check box: " ^ state)

let () = Unit1_form.on "TriStateCheckClick" (fun self ev -> tri_state_check_click self (Ccl.CheckBox.of_component (Ccl.Event.sender ev)))

let radio_button_click self = status self "A radio button was picked"

let () = Unit1_form.on "RadioButtonClick" (fun self _ -> radio_button_click self)

(* The radio group paints the color preview of the lists group. *)
let color_group_selection_changed (self : Unit1_form.t) (sender : Ccl.RadioGroup.t) =
  let name, color = List.nth [ ("Red", "clRed"); ("Green", "clLime"); ("Blue", "clBlue") ] (clamp_index 3 (Ccl.RadioGroup.item_index sender)) in
  Ccl.Shape.set_brush_color self.color_preview color;
  status self ("Radio group: " ^ name)

let () = Unit1_form.on "ColorGroupSelectionChanged" (fun self ev -> color_group_selection_changed self (Ccl.RadioGroup.of_component (Ccl.Event.sender ev)))

let style_group_item_click self = status self "A check group item was clicked"

let () = Unit1_form.on "StyleGroupItemClick" (fun self _ -> style_group_item_click self)

(* The memo's pop-up menu. *)
let clear_memo_item_click (self : Unit1_form.t) = Ccl.Memo.clear self.memo1

let () = Unit1_form.on "ClearMemoItemClick" (fun self _ -> clear_memo_item_click self)

let reset_memo_item_click (self : Unit1_form.t) = Ccl.Memo.set_lines self.memo1 ~lines:memo_lines

let () = Unit1_form.on "ResetMemoItemClick" (fun self _ -> reset_memo_item_click self)

let list_box1_click (self : Unit1_form.t) = status self ("List box: " ^ Ccl.ListBox.selected_text self.list_box1)

let () = Unit1_form.on "ListBox1Click" (fun self _ -> list_box1_click self)

let combo_box1_select (self : Unit1_form.t) = status self ("Combo box: " ^ Ccl.ComboBox.text self.combo_box1)

let () = Unit1_form.on "ComboBox1Select" (fun self _ -> combo_box1_select self)

let scroll_bar1_change (self : Unit1_form.t) = Ccl.Label.set_caption self.scroll_label (Printf.sprintf "Scroll bar: %d" (Ccl.ScrollBar.position self.scroll_bar1))

let () = Unit1_form.on "ScrollBar1Change" (fun self _ -> scroll_bar1_change self)

let check_list_box1_click_check (self : Unit1_form.t) =
  status self (Printf.sprintf "Checked rows: %d" (List.length (Ccl.CheckListBox.checked_indexes self.check_list_box1)))

let () = Unit1_form.on "CheckListBox1ClickCheck" (fun self _ -> check_list_box1_click_check self)

(* The color box and the color list both color the preview shape. *)
let color_box1_change (self : Unit1_form.t) = Ccl.Shape.set_brush_color self.color_preview (Ccl.ColorBox.selected self.color_box1)

let () = Unit1_form.on "ColorBox1Change" (fun self _ -> color_box1_change self)

let color_list_box1_change (self : Unit1_form.t) = Ccl.Shape.set_brush_color self.color_preview (Ccl.ColorListBox.selected self.color_list_box1)

let () = Unit1_form.on "ColorListBox1Change" (fun self _ -> color_list_box1_change self)

(* ------------------------------------------------------------------------------------------------------------ *)
(* Page 2, Edits and pickers                                                                                    *)
(* ------------------------------------------------------------------------------------------------------------ *)

let edit1_change (self : Unit1_form.t) (sender : Ccl.Edit.t) =
  Ccl.Label.set_caption self.echo_label (Printf.sprintf "%d characters" (String.length (Ccl.Edit.text sender)))

let () = Unit1_form.on "Edit1Change" (fun self ev -> edit1_change self (Ccl.Edit.of_component (Ccl.Event.sender ev)))

let phone_edit_change (self : Unit1_form.t) (sender : Ccl.MaskEdit.t) = status self ("Phone: " ^ Ccl.MaskEdit.text sender)

let () = Unit1_form.on "PhoneEditChange" (fun self ev -> phone_edit_change self (Ccl.MaskEdit.of_component (Ccl.Event.sender ev)))

let spin_edit1_change (self : Unit1_form.t) (sender : Ccl.SpinEdit.t) = status self (Printf.sprintf "Spin edit: %d" (Ccl.SpinEdit.value sender))

let () = Unit1_form.on "SpinEdit1Change" (fun self ev -> spin_edit1_change self (Ccl.SpinEdit.of_component (Ccl.Event.sender ev)))

let float_spin_edit1_change (self : Unit1_form.t) (sender : Ccl.FloatSpinEdit.t) = status self (Printf.sprintf "Float spin edit: %g" (Ccl.FloatSpinEdit.value sender))

let () = Unit1_form.on "FloatSpinEdit1Change" (fun self ev -> float_spin_edit1_change self (Ccl.FloatSpinEdit.of_component (Ccl.Event.sender ev)))

let edit_button1_button_click (self : Unit1_form.t) = Ccl.Label.set_caption self.picked_label "The edit's button was clicked"

let () = Unit1_form.on "EditButton1ButtonClick" (fun self _ -> edit_button1_button_click self)

(* [AcceptFileName] and [AcceptDirectory] carry the chosen path as [Ccl.Args.StringArgs]; the control's own text has it
   too, so these handlers just say that something was accepted. *)
let file_name_edit1_accept_file_name (self : Unit1_form.t) = Ccl.Label.set_caption self.picked_label "A file name was accepted"

let () = Unit1_form.on "FileNameEdit1AcceptFileName" (fun self _ -> file_name_edit1_accept_file_name self)

let directory_edit1_accept_directory (self : Unit1_form.t) = Ccl.Label.set_caption self.picked_label "A folder was accepted"

let () = Unit1_form.on "DirectoryEdit1AcceptDirectory" (fun self _ -> directory_edit1_accept_directory self)

let date_picker1_change (self : Unit1_form.t) (sender : Ccl.DateTimePicker.t) = Ccl.Label.set_caption self.picked_label ("Date picker: " ^ Ccl.DateTimePicker.date sender)

let () = Unit1_form.on "DatePicker1Change" (fun self ev -> date_picker1_change self (Ccl.DateTimePicker.of_component (Ccl.Event.sender ev)))

let month_calendar1_change (self : Unit1_form.t) (sender : Ccl.MonthCalendar.t) = Ccl.Label.set_caption self.calendar_label ("Picked " ^ Ccl.MonthCalendar.date sender)

let () = Unit1_form.on "MonthCalendar1Change" (fun self ev -> month_calendar1_change self (Ccl.MonthCalendar.of_component (Ccl.Event.sender ev)))

(* The track bar moves the progress bar and its label. *)
let track_bar1_change (self : Unit1_form.t) (sender : Ccl.TrackBar.t) =
  let p = Ccl.TrackBar.position sender in
  Ccl.ProgressBar.set_position self.progress_bar1 p;
  Ccl.Label.set_caption self.progress_label (Printf.sprintf "Progress bar: %d %%" p)

let () = Unit1_form.on "TrackBar1Change" (fun self ev -> track_bar1_change self (Ccl.TrackBar.of_component (Ccl.Event.sender ev)))

(* ------------------------------------------------------------------------------------------------------------ *)
(* Page 3, Lists and trees                                                                                      *)
(* ------------------------------------------------------------------------------------------------------------ *)

let tree_view1_change (self : Unit1_form.t) =
  let i = Ccl.TreeView.selected self.tree_view1 in
  if i >= 0 then status self ("Tree node: " ^ Ccl.TreeView.node_text self.tree_view1 ~node:i)

let () = Unit1_form.on "TreeView1Change" (fun self _ -> tree_view1_change self)

let header_control1_section_click self = status self "A header section was clicked"

let () = Unit1_form.on "HeaderControl1SectionClick" (fun self _ -> header_control1_section_click self)

let list_view1_click (self : Unit1_form.t) =
  let i = Ccl.ListView.selected self.list_view1 in
  if i >= 0 then
    status self (Printf.sprintf "%s is from %s" (Ccl.ListView.caption self.list_view1 ~index:i) (Ccl.ListView.sub_item self.list_view1 ~index:i ~col:0))

let () = Unit1_form.on "ListView1Click" (fun self _ -> list_view1_click self)

(* A tab control changes what one label says (it does not hold pages of controls). *)
let tab_control1_change (self : Unit1_form.t) (sender : Ccl.TabControl.t) =
  let tab = List.nth [ "General"; "Layout"; "Colors" ] (clamp_index 3 (Ccl.TabControl.tab_index sender)) in
  Ccl.Label.set_caption self.tab_label (Printf.sprintf "One control, several tabs. This is %s." tab)

let () = Unit1_form.on "TabControl1Change" (fun self ev -> tab_control1_change self (Ccl.TabControl.of_component (Ccl.Event.sender ev)))

let inner_pages_change self = status self "The inner page control changed page"

let () = Unit1_form.on "InnerPagesChange" (fun self _ -> inner_pages_change self)

(* Next page, wrapping round. *)
let inner_next_button_click (self : Unit1_form.t) =
  let i = Ccl.PageControl.active_page_index self.inner_pages and n = Ccl.PageControl.page_count self.inner_pages in
  ignore (Ccl.PageControl.select_page_index self.inner_pages ~index:((i + 1) mod n))

let () = Unit1_form.on "InnerNextButtonClick" (fun self _ -> inner_next_button_click self)

(* ------------------------------------------------------------------------------------------------------------ *)
(* Page 4, Grids                                                                                                *)
(* ------------------------------------------------------------------------------------------------------------ *)

(* Fills the grid with a multiplication table ([multiplication_table] is pure and tested); row 0 and column 0 are the
   grid's fixed header cells. *)
let fill_grid_button_click (self : Unit1_form.t) =
  let cols = Ccl.StringGrid.col_count self.string_grid1 and rows = Ccl.StringGrid.row_count self.string_grid1 in
  List.iteri (fun row line -> List.iteri (fun col text -> Ccl.StringGrid.set_cell self.string_grid1 ~col ~row ~text) line) (multiplication_table rows cols)

let () = Unit1_form.on "FillGridButtonClick" (fun self _ -> fill_grid_button_click self)

let clear_grid_button_click (self : Unit1_form.t) = Ccl.StringGrid.clear self.string_grid1

let () = Unit1_form.on "ClearGridButtonClick" (fun self _ -> clear_grid_button_click self)

(* The event carries the cell; the typed arguments have a getter per field. *)
let string_grid1_select_cell (self : Unit1_form.t) (sender : Ccl.StringGrid.t) (args : Ccl.Args.SelectCellArgs.t) =
  let col = Ccl.Args.SelectCellArgs.col args and row = Ccl.Args.SelectCellArgs.row args in
  Ccl.Label.set_caption self.grid_label (Printf.sprintf "Cell (%d, %d) = %S" col row (Ccl.StringGrid.cell sender ~col ~row))

let () =
  Unit1_form.on "StringGrid1SelectCell" (fun self ev ->
      string_grid1_select_cell self (Ccl.StringGrid.of_component (Ccl.Event.sender ev)) (Ccl.Args.SelectCellArgs.of_args (Ccl.Event.args ev)))

(* ------------------------------------------------------------------------------------------------------------ *)
(* Page 5, Layout: nothing to do in code (that is the point of Align and Anchors); a splitter and a button report. *)
(* ------------------------------------------------------------------------------------------------------------ *)

let splitter1_moved self = status self "The splitter was moved"

let () = Unit1_form.on "Splitter1Moved" (fun self _ -> splitter1_moved self)

let scroll_button_click self = status self "You scrolled the scroll box to reach this button"

let () = Unit1_form.on "ScrollButtonClick" (fun self _ -> scroll_button_click self)

(* ------------------------------------------------------------------------------------------------------------ *)
(* Page 6, Menus, actions, timer                                                                                *)
(* ------------------------------------------------------------------------------------------------------------ *)

(* The action runs from its button and from the Edit menu. *)
let say_action_execute self =
  log_line self "Hello from the action.";
  status self "Action executed"

let () = Unit1_form.on "SayActionExecute" (fun self _ -> say_action_execute self)

let say_item_click self = say_action_execute self

let () = Unit1_form.on "SayItemClick" (fun self _ -> say_item_click self)

let action_enabled_check_click (self : Unit1_form.t) (sender : Ccl.CheckBox.t) = Ccl.Action.set_enabled self.say_action (Ccl.CheckBox.checked sender)

let () = Unit1_form.on "ActionEnabledCheckClick" (fun self ev -> action_enabled_check_click self (Ccl.CheckBox.of_component (Ccl.Event.sender ev)))

let timer_check_click (self : Unit1_form.t) (sender : Ccl.CheckBox.t) = Ccl.Timer.set_enabled self.timer1 (Ccl.CheckBox.checked sender)

let () = Unit1_form.on "TimerCheckClick" (fun self ev -> timer_check_click self (Ccl.CheckBox.of_component (Ccl.Event.sender ev)))

(* One tick a second: the progress bar counts 0 to 10 and round again (the form keeps the count, no variable). *)
let timer1_timer (self : Unit1_form.t) =
  let n = (Ccl.ProgressBar.position self.tick_bar + 1) mod 11 in
  Ccl.ProgressBar.set_position self.tick_bar n;
  Ccl.Label.set_caption self.tick_label (Printf.sprintf "Ticks: %d" n)

let () = Unit1_form.on "Timer1Timer" (fun self _ -> timer1_timer self)

let balloon_button_click (self : Unit1_form.t) = Ccl.TrayIcon.show_balloon_hint self.tray_icon1 ~title:"Control Gallery" ~hint:"Hello from the tray icon"

let () = Unit1_form.on "BalloonButtonClick" (fun self _ -> balloon_button_click self)

(* ------------------------------------------------------------------------------------------------------------ *)
(* Page 7, Dialogs                                                                                              *)
(* ------------------------------------------------------------------------------------------------------------ *)

(* The button, the menu item and the tool button of each of these share one handler. *)
let open_button_click (self : Unit1_form.t) =
  if_ok (fun () -> Ccl.OpenDialog.execute self.open_dialog1) (fun () -> answer self ("Open: " ^ Ccl.OpenDialog.file_name self.open_dialog1))

let () = Unit1_form.on "OpenButtonClick" (fun self _ -> open_button_click self)

let save_button_click (self : Unit1_form.t) =
  if_ok (fun () -> Ccl.SaveDialog.execute self.save_dialog1) (fun () -> answer self ("Save as: " ^ Ccl.SaveDialog.file_name self.save_dialog1))

let () = Unit1_form.on "SaveButtonClick" (fun self _ -> save_button_click self)

let folder_button_click (self : Unit1_form.t) =
  if_ok (fun () -> Ccl.SelectDirectoryDialog.execute self.select_directory_dialog1) (fun () -> answer self ("Folder: " ^ Ccl.SelectDirectoryDialog.file_name self.select_directory_dialog1))

let () = Unit1_form.on "FolderButtonClick" (fun self _ -> folder_button_click self)

let color_button_click (self : Unit1_form.t) =
  if_ok
    (fun () -> Ccl.ColorDialog.execute self.color_dialog1)
    (fun () ->
      let color = Ccl.ColorDialog.color self.color_dialog1 in
      Ccl.Memo.set_color self.dialog_memo color;
      answer self ("Color: " ^ color))

let () = Unit1_form.on "ColorButtonClick" (fun self _ -> color_button_click self)

let font_button_click (self : Unit1_form.t) =
  if_ok
    (fun () -> Ccl.FontDialog.execute self.font_dialog1)
    (fun () -> answer self (Printf.sprintf "Font: %s, %d pt" (Ccl.FontDialog.font_name self.font_dialog1) (Ccl.FontDialog.font_size self.font_dialog1)))

let () = Unit1_form.on "FontButtonClick" (fun self _ -> font_button_click self)

let find_button_click (self : Unit1_form.t) = ignore (Ccl.FindDialog.execute self.find_dialog1)

let () = Unit1_form.on "FindButtonClick" (fun self _ -> find_button_click self)

let task_button_click (self : Unit1_form.t) =
  Ccl.TaskDialog.set_title self.task_dialog1 "A task dialog";
  Ccl.TaskDialog.set_text self.task_dialog1 "A task dialog has a title, text, buttons and an icon.";
  if_ok (fun () -> Ccl.TaskDialog.execute self.task_dialog1) (fun () -> answer self "Task dialog: answered")

let () = Unit1_form.on "TaskButtonClick" (fun self _ -> task_button_click self)

(* The Find dialog's [OnFind]: selects the first hit in the memo ([find_ignoring_case] is pure and tested). *)
let find_dialog1_find (self : Unit1_form.t) =
  let needle = Ccl.FindDialog.find_text self.find_dialog1 in
  let hay = String.concat "" (List.map (fun l -> l ^ "\n") (Ccl.Memo.lines self.dialog_memo)) in
  match find_ignoring_case needle hay with
  | Some start ->
      Ccl.Memo.select self.dialog_memo ~start ~length:(String.length needle);
      answer self (Printf.sprintf "Found at %d" start)
  | None -> answer self ("Not found: " ^ needle)

let () = Unit1_form.on "FindDialog1Find" (fun self _ -> find_dialog1_find self)

(* ------------------------------------------------------------------------------------------------------------ *)
(* Page 8, Graphics: a paint box draws with the canvas of its paint event                                       *)
(* ------------------------------------------------------------------------------------------------------------ *)

(* Draws a ring of circles ([ring_points]), as many as the track bar says, on a rectangle with a diagonal.  The canvas
   keeps a pen (outline) and a brush (fill); a color is an int, 0xRRGGBB.  The event's arguments are the canvas. *)
let paint_box1_paint (self : Unit1_form.t) (sender : Ccl.PaintBox.t) (args : Ccl.Args.PaintArgs.t) =
  let canvas : Ccl.Canvas.t = args in
  let w = Ccl.PaintBox.width sender and h = Ccl.PaintBox.height sender in
  let n = Ccl.TrackBar.position self.dots_track and outline = Ccl.CheckBox.checked self.outline_check in
  Ccl.Canvas.set_brush canvas ~color:0xFFFFFF;
  Ccl.Canvas.fill_rect canvas ~r:(0, 0, w, h);
  Ccl.Canvas.set_pen canvas ~color:0x808080 ~width:1;
  Ccl.Canvas.rectangle canvas ~r:(0, 0, w - 1, h - 1);
  Ccl.Canvas.line canvas ~x1:0 ~y1:0 ~x2:(w - 1) ~y2:(h - 1);
  let ring = min w h / 3 in
  let dot = max 8 (ring / 3) in
  List.iteri
    (fun k (x, y) ->
      Ccl.Canvas.set_pen canvas ~color:0x303030 ~width:1;
      Ccl.Canvas.set_brush canvas ~color:(if outline then 0xFFFFFF else shade k n);
      Ccl.Canvas.ellipse canvas ~r:(x - dot, y - dot, x + dot, y + dot))
    (ring_points n ring (w / 2, h / 2));
  Ccl.Canvas.set_brush canvas ~color:0xFFFFFF;
  Ccl.Canvas.text_out canvas ~x:8 ~y:8 ~text:(Printf.sprintf "%d circles" n)

let () =
  Unit1_form.on "PaintBox1Paint" (fun self ev ->
      paint_box1_paint self (Ccl.PaintBox.of_component (Ccl.Event.sender ev)) (Ccl.Args.PaintArgs.of_args (Ccl.Event.args ev)))

(* The track bar and the check box only ask the box to paint again. *)
let dots_track_change (self : Unit1_form.t) = Ccl.PaintBox.repaint self.paint_box1

let () = Unit1_form.on "DotsTrackChange" (fun self _ -> dots_track_change self)

let outline_check_click (self : Unit1_form.t) = Ccl.PaintBox.repaint self.paint_box1

let () = Unit1_form.on "OutlineCheckClick" (fun self _ -> outline_check_click self)

(* ------------------------------------------------------------------------------------------------------------ *)
(* Page 9, Dashboard                                                                                            *)
(* ------------------------------------------------------------------------------------------------------------ *)

let kpi_card_click (self : Unit1_form.t) (sender : Ccl.KpiCard.t) = status self ("KPI card: " ^ Ccl.KpiCard.title sender)

let () = Unit1_form.on "KpiCardClick" (fun self ev -> kpi_card_click self (Ccl.KpiCard.of_component (Ccl.Event.sender ev)))

(* The track bar sets the gauges' values (the gauges animate to them). *)
let load_track_change (self : Unit1_form.t) (sender : Ccl.TrackBar.t) =
  let p = Ccl.TrackBar.position sender in
  Ccl.RadialGauge.set_value self.cpu_gauge (float_of_int p);
  Ccl.LinearGauge.set_value self.memory_gauge (float_of_int (p * 4 / 5));
  Ccl.LinearGauge.set_value self.disk_gauge (float_of_int (100 - (p / 2)));
  Ccl.Label.set_caption self.load_label (Printf.sprintf "Load: %d %%" p)

let () = Unit1_form.on "LoadTrackChange" (fun self ev -> load_track_change self (Ccl.TrackBar.of_component (Ccl.Event.sender ev)))

(* ------------------------------------------------------------------------------------------------------------ *)
(* Page 11, Web view                                                                                            *)
(* ------------------------------------------------------------------------------------------------------------ *)

let web_button_click (self : Unit1_form.t) =
  Ccl.WebView.load_html self.web_view1 ~html:"<h2>Another page</h2><p>Written by <code>web_button_click</code> in unit1.ml.</p><ul><li>OCaml</li><li>CCL</li></ul>"

let () = Unit1_form.on "WebButtonClick" (fun self _ -> web_button_click self)

(* rust-studio: the form's create, linking this unit before the form exists (keep it last) *)
let create = Unit1_form.create
