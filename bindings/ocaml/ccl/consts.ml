(* Ccl.Consts: the enumerations of the C ABI (ccl.h) as variants. *)

(** The keys held while an event happened ([CCL_SHIFT_*] bits). *)
type shift = Shift | Alt | Ctrl | Left_button | Right_button | Middle_button | Double_click | Meta

let shift_bits = [ (Shift, 1); (Alt, 2); (Ctrl, 4); (Left_button, 8); (Right_button, 16); (Middle_button, 32); (Double_click, 64); (Meta, 128) ]
let shift_of_int n = List.filter_map (fun (s, bit) -> if n land bit <> 0 then Some s else None) shift_bits
let shift_to_int l = List.fold_left (fun acc s -> acc lor List.assoc s shift_bits) 0 l

type mouse_button = Left | Right | Middle

let mouse_button_of_int = function 1 -> Right | 2 -> Middle | _ -> Left
let mouse_button_to_int = function Left -> 0 | Right -> 1 | Middle -> 2

(** What a form does when it closes ([CCL_CA_*]). *)
type close_action = No_action | Hide | Free | Minimize

let close_action_of_int = function 1 -> Hide | 2 -> Free | 3 -> Minimize | _ -> No_action
let close_action_to_int = function No_action -> 0 | Hide -> 1 | Free -> 2 | Minimize -> 3

type message_type = Warning | Error | Information | Confirmation | Custom

let message_type_to_int = function Warning -> 0 | Error -> 1 | Information -> 2 | Confirmation -> 3 | Custom -> 4

(** Buttons of a message dialog ([CCL_BTN_*] bits). *)
type button = Yes | No | Ok | Cancel | Abort | Retry | Ignore | All | No_to_all | Yes_to_all | Close

let button_bit = function
  | Yes -> 1 | No -> 2 | Ok -> 4 | Cancel -> 8 | Abort -> 16 | Retry -> 32 | Ignore -> 64
  | All -> 128 | No_to_all -> 256 | Yes_to_all -> 512 | Close -> 1024

(** The result of a modal form or dialog ([CCL_MR_*]). *)
type modal_result =
  | Mr_none | Mr_ok | Mr_cancel | Mr_abort | Mr_retry | Mr_ignore | Mr_yes | Mr_no | Mr_all | Mr_no_to_all | Mr_yes_to_all | Mr_close

let modal_result_of_int = function
  | 1 -> Mr_ok | 2 -> Mr_cancel | 3 -> Mr_abort | 4 -> Mr_retry | 5 -> Mr_ignore | 6 -> Mr_yes
  | 7 -> Mr_no | 8 -> Mr_all | 9 -> Mr_no_to_all | 10 -> Mr_yes_to_all | 11 -> Mr_close | _ -> Mr_none

(** [message_dlg app ~caption ~message ~kind buttons]: shows a message box and says which button closed it. *)
let message_dlg app ~caption ~message ~kind buttons =
  modal_result_of_int (App.message_dlg_raw app caption message (message_type_to_int kind) (List.fold_left (fun a b -> a lor button_bit b) 0 buttons))
