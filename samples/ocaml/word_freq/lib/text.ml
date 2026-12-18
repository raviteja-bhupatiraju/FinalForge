(* Text processing: counting, grouping and generating.

   The same job, counting words, done two ways, then three more tools built on
   the same pieces.  Comparing the two ways is a good way to learn when to use
   an immutable [Map] and when a mutable [Hashtbl]. *)

module SMap = Map.Make (String)

(* ---- tokenizing ----------------------------------------------------------- *)

(* Lower-case words made of letters and apostrophes; everything else separates. *)
let words (text : string) : string list =
  let is_word_char c = (c >= 'a' && c <= 'z') || c = '\'' in
  let b = Buffer.create 16 and out = ref [] in
  let flush () =
    if Buffer.length b > 0 then (
      out := Buffer.contents b :: !out;
      Buffer.clear b)
  in
  String.iter
    (fun c ->
      let c = Char.lowercase_ascii c in
      if is_word_char c then Buffer.add_char b c else flush ())
    text;
  flush ();
  List.rev !out

(* ---- counting, two ways ----------------------------------------------------- *)

(* 1. Immutable: fold the words into a Map.  [update] says what to do whether or
   not the key is there.  The old map is never touched. *)
let freq_map (ws : string list) : int SMap.t =
  List.fold_left
    (fun m w ->
      SMap.update w (function None -> Some 1 | Some n -> Some (n + 1)) m)
    SMap.empty ws

(* 2. Mutable: a hash table that we update in place.  Faster for huge inputs, and
   the table is contained inside this function, so callers still see a pure
   function: words in, bindings out. *)
let freq_table (ws : string list) : (string * int) list =
  let t = Hashtbl.create 256 in
  List.iter
    (fun w ->
      Hashtbl.replace t w (1 + Option.value ~default:0 (Hashtbl.find_opt t w)))
    ws;
  Hashtbl.fold (fun w n acc -> (w, n) :: acc) t [] |> List.sort compare

(* Most frequent first; ties in alphabetical order so the answer is deterministic. *)
let top n (bindings : (string * int) list) =
  List.sort
    (fun (w1, n1) (w2, n2) -> if n1 <> n2 then compare n2 n1 else compare w1 w2)
    bindings
  |> List.filteri (fun i _ -> i < n)

let stopwords =
  [
    "the";
    "a";
    "an";
    "and";
    "of";
    "is";
    "in";
    "it";
    "to";
    "at";
    "on";
    "by";
    "are";
    "was";
    "has";
    "have";
    "will";
    "but";
    "for";
    "from";
    "i";
    "she";
    "he";
    "they";
    "them";
    "all";
    "s";
  ]

let without_stopwords ws = List.filter (fun w -> not (List.mem w stopwords)) ws

(* A text bar chart. *)
let histogram ?(width = 30) rows =
  let biggest = List.fold_left (fun m (_, n) -> max m n) 1 rows in
  String.concat "\n"
    (List.map
       (fun (w, n) ->
         Printf.sprintf "%-10s %3d %s" w n
           (String.make (max 1 (n * width / biggest)) '#'))
       rows)

(* ---- bigrams ------------------------------------------------------------- *)

(* Pairs of neighbouring words: "green tea", "tea is", ... *)
let bigrams (ws : string list) : (string * string) list =
  match ws with
  | [] -> []
  | _ :: tail ->
      List.combine (List.filteri (fun i _ -> i < List.length tail) ws) tail

(* ---- anagram groups ------------------------------------------------------- *)

(* Words with the same letters share a key: "silent" and "listen" -> "eilnst". *)
let letters_key w =
  String.to_seq w |> List.of_seq |> List.sort compare |> List.to_seq
  |> String.of_seq

let anagram_groups (ws : string list) : string list list =
  let t = Hashtbl.create 64 in
  List.iter
    (fun w ->
      let k = letters_key w in
      let group = Option.value ~default:[] (Hashtbl.find_opt t k) in
      if not (List.mem w group) then Hashtbl.replace t k (w :: group))
    ws;
  Hashtbl.fold
    (fun _ g acc ->
      if List.length g > 1 then List.sort compare g :: acc else acc)
    t []
  |> List.sort compare

(* ---- a Markov chain --------------------------------------------------------- *)

(* For every word, remember the words that followed it.  To write new text:
   pick a start, then repeatedly pick a random follower of the last word. *)
let successors (ws : string list) : string list SMap.t =
  List.fold_left
    (fun m (a, b) ->
      SMap.update a (function None -> Some [ b ] | Some l -> Some (b :: l)) m)
    SMap.empty (bigrams ws)

let generate ?(seed = 1) ~length (ws : string list) : string =
  match ws with
  | [] -> ""
  | first :: _ ->
      let next = successors ws in
      let rng = Random.State.make [| seed |] in
      let pick l = List.nth l (Random.State.int rng (List.length l)) in
      let rec go w n acc =
        if n = 0 then List.rev acc
        else
          match SMap.find_opt w next with
          | Some followers ->
              let w' = pick followers in
              go w' (n - 1) (w' :: acc)
          | None -> go first (n - 1) acc (* dead end: start over *)
      in
      String.concat " " (go first (length - 1) [ first ])
