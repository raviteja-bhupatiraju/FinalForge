(** The library's logic: plain OCaml, no C. [Exports] registers it for the C stubs,
    tests/test_logic.ml tests it. *)

open Bigarray

(** Memory owned by the caller, seen without copying (see stubs.c). *)
type bytes_view = (int, int8_unsigned_elt, c_layout) Array1.t

type floats_view = (float, float64_elt, c_layout) Array1.t

let version = 1

(** [add a b] is [a + b], wrapping around on overflow. *)
let add = Int64.add

(** [fib n] is the n-th Fibonacci number modulo 2^64; the [int64] holds the unsigned bits. *)
let fib n =
  let rec go n a b = if n = 0 then a else go (n - 1) b (Int64.add a b) in
  go n 0L 1L

(** The Adler-32 checksum of the bytes (the one zlib uses). *)
let adler32 (data : bytes_view) =
  let a = ref 1 and b = ref 0 in
  for i = 0 to Array1.dim data - 1 do
    a := (!a + Array1.unsafe_get data i) mod 65521;
    b := (!b + !a) mod 65521
  done;
  (!b lsl 16) lor !a

let is_space c = c = 32 || (c >= 9 && c <= 13)

(** The runs of bytes that are not ASCII whitespace. *)
let word_count (text : bytes_view) =
  let words = ref 0 and in_word = ref false in
  for i = 0 to Array1.dim text - 1 do
    if is_space (Array1.unsafe_get text i) then in_word := false
    else if not !in_word then (
      in_word := true;
      incr words)
  done;
  !words

(** [stats values out] writes minimum, maximum and mean into [out] (3 doubles) and returns
    0; returns 1, leaving [out] alone, when there are no values. *)
let stats (values : floats_view) (out : floats_view) =
  let n = Array1.dim values in
  if n = 0 then 1
  else begin
    let lo = ref values.{0} and hi = ref values.{0} and sum = ref 0.0 in
    for i = 0 to n - 1 do
      let v = Array1.unsafe_get values i in
      lo := Float.min !lo v;
      hi := Float.max !hi v;
      sum := !sum +. v
    done;
    out.{0} <- !lo;
    out.{1} <- !hi;
    out.{2} <- !sum /. float_of_int n;
    0
  end

(** Hands out consecutive numbers. *)
module Counter = struct
  type t = { mutable next : int64 }

  let create start = { next = start }

  let next c =
    let n = c.next in
    c.next <- Int64.succ n;
    n
end

(** [greeting name] is ["Hello, <name>!"]. *)
let greeting name = "Hello, " ^ name ^ "!"
