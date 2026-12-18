(* Parser combinators from scratch.

   A parser is just a function: give it the text and a position, and it either
   fails or returns a value and the new position.

       type 'a t = string -> int -> ('a * int, error) result

   Everything else here builds bigger parsers out of smaller ones.  There is no
   grammar file and no generator: a grammar is ordinary OCaml code. *)

type error = { pos : int; expected : string list }
type 'a t = string -> int -> ('a * int, error) result

(* ---- the building blocks ----------------------------------------------- *)

let return x : 'a t = fun _ i -> Ok (x, i)
let fail msg : 'a t = fun _ i -> Error { pos = i; expected = [ msg ] }

(* [bind p f]: run [p], then feed its result to [f] to get the NEXT parser.
   This is what lets later parsing depend on earlier results. *)
let bind (p : 'a t) (f : 'a -> 'b t) : 'b t =
 fun s i -> match p s i with Ok (x, j) -> f x s j | Error e -> Error e

let map f (p : 'a t) : 'b t =
 fun s i -> match p s i with Ok (x, j) -> Ok (f x, j) | Error e -> Error e

(* Binding operators let a parser read like a recipe. *)
let ( let* ) = bind
let ( let+ ) p f = map f p

let ( and+ ) a b =
  let* x = a in
  let+ y = b in
  (x, y)

(* When both alternatives fail, report the one that got FURTHER, so error
   messages point at the real problem, not at the start of the line. *)
let merge e1 e2 =
  if e1.pos > e2.pos then e1
  else if e2.pos > e1.pos then e2
  else
    {
      e1 with
      expected =
        e1.expected
        @ List.filter (fun x -> not (List.mem x e1.expected)) e2.expected;
    }

(* [p <|> q]: try [p]; if it fails, try [q] from the same place. *)
let ( <|> ) (p : 'a t) (q : 'a t) : 'a t =
 fun s i ->
  match p s i with
  | Ok _ as r -> r
  | Error e1 -> (
      match q s i with Ok _ as r -> r | Error e2 -> Error (merge e1 e2))

let satisfy ~expected pred : char t =
 fun s i ->
  if i < String.length s && pred s.[i] then Ok (s.[i], i + 1)
  else Error { pos = i; expected = [ expected ] }

let char c = satisfy ~expected:(Printf.sprintf "%C" c) (fun x -> x = c)

(* Replace what a parser says it expected: "a number" beats "'0' or '1' or ...". *)
let label name (p : 'a t) : 'a t =
 fun s i ->
  match p s i with
  | Ok _ as r -> r
  | Error e -> Error { e with expected = [ name ] }

(* Repeat a parser zero or more times.  A loop, so long inputs do not
   overflow the stack. *)
let many (p : 'a t) : 'a list t =
 fun s i ->
  let rec go acc i =
    match p s i with
    | Ok (x, j) when j > i -> go (x :: acc) j
    | Error e when e.pos > i ->
        Error e (* it got part-way in: a real error, not "no more items" *)
    | _ -> Ok (List.rev acc, i)
  in
  go [] i

let many1 p =
  let* x = p in
  let+ xs = many p in
  x :: xs

let optional p = map Option.some p <|> return None

let sep_by p sep =
  (let* x = p in
   let+ xs =
     many
       (let* _ = sep in
        p)
   in
   x :: xs)
  <|> return []

let between o c p =
  let* _ = o in
  let* x = p in
  let+ _ = c in
  x

(* [chainl1 p op]: one or more [p] joined by a left-associative operator.  This
   one function handles all of "1 - 2 - 3" = "(1 - 2) - 3". *)
let chainl1 (p : 'a t) (op : ('a -> 'a -> 'a) t) : 'a t =
 fun s i ->
  match p s i with
  | Error e -> Error e
  | Ok (x, j) ->
      let rec go acc j =
        match op s j with
        | Error _ -> Ok (acc, j) (* no operator: the chain is over *)
        | Ok (f, k) -> (
            match p s k with Ok (y, l) -> go (f acc y) l | Error e -> Error e)
      in
      go x j

let eof : unit t =
 fun s i ->
  if i = String.length s then Ok ((), i)
  else Error { pos = i; expected = [ "end of input" ] }

(* ---- character classes ------------------------------------------------- *)

let is_digit c = c >= '0' && c <= '9'
let is_space c = c = ' ' || c = '\n' || c = '\t' || c = '\r'
let digit = satisfy ~expected:"a digit" is_digit
let string_of_chars cs = String.init (List.length cs) (List.nth cs)

(* [;] starts a comment that runs to the end of the line. *)
let comment =
  let* _ = char ';' in
  let+ _ = many (satisfy ~expected:"comment text" (fun c -> c <> '\n')) in
  ()

let blank = map ignore (satisfy ~expected:"whitespace" is_space) <|> comment
let spaces = map ignore (many blank)

(* A "lexeme" is a token followed by any spaces, so the grammar itself never
   has to mention whitespace. *)
let lexeme p =
  let* x = p in
  let+ () = spaces in
  x

let symbol c = lexeme (char c)

let integer : int t =
  label "a number"
    (lexeme
       (let* sign = optional (char '-') in
        let+ ds = many1 digit in
        let n = int_of_string (string_of_chars ds) in
        if sign = None then n else -n))

(* ---- running a parser, with a readable error --------------------------- *)

let line_col s pos =
  let line = ref 1 and col = ref 1 in
  String.iteri
    (fun i c ->
      if i < pos then
        if c = '\n' then (
          incr line;
          col := 1)
        else incr col)
    s;
  (!line, !col)

let run (p : 'a t) (s : string) : ('a, string) result =
  let whole =
    let* () = spaces in
    let* x = p in
    let+ () = eof in
    x
  in
  match whole s 0 with
  | Ok (x, _) -> Ok x
  | Error { pos; expected } ->
      let l, c = line_col s pos in
      Error
        (Printf.sprintf "line %d, column %d: expected %s" l c
           (String.concat " or " expected))
