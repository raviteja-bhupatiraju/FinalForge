(* The pure helpers of the control gallery: the maths and the text the handlers in bin/unit1.ml use, so that they can
   be tested without a window. *)

(** [ring_points n radius (cx, cy)]: [n] points evenly spaced on a circle, the first one to the right of the center.
    The paint box draws a circle on each. *)
let ring_points n radius (cx, cy) =
  List.init (max 0 n) (fun k ->
      let a = 2. *. Float.pi *. float_of_int k /. float_of_int n in
      let at f = int_of_float (Float.round (float_of_int radius *. f a)) in
      (cx + at cos, cy + at sin))

(** The color ([0xRRGGBB]) of circle [k] of [n]: from green to red. *)
let shade k n =
  let t = 255 * k / max 1 n in
  (t * 0x10000) + ((255 - t) * 0x100) + 0x40

(** The cells of a multiplication table of [rows] x [cols] cells, header row and column included (the corner is
    empty): the string grid is filled from this. *)
let multiplication_table rows cols =
  let header = "" :: List.init (max 0 (cols - 1)) (fun c -> string_of_int (c + 1)) in
  let line r = string_of_int r :: List.init (max 0 (cols - 1)) (fun c -> string_of_int (r * (c + 1))) in
  header :: List.init (max 0 (rows - 1)) (fun r -> line (r + 1))

(** The index of the first hit of [needle] in [hay], ignoring case; [None] for an empty needle. *)
let find_ignoring_case needle hay =
  let needle = String.lowercase_ascii needle and hay = String.lowercase_ascii hay in
  let n = String.length needle and h = String.length hay in
  if n = 0 then None
  else
    let rec from i = if i + n > h then None else if String.sub hay i n = needle then Some i else from (i + 1) in
    from 0

(** [clamp_index n i]: [i] kept inside [0 .. n - 1] (a list of names picked by a control's index). *)
let clamp_index n i = max 0 (min (n - 1) i)
