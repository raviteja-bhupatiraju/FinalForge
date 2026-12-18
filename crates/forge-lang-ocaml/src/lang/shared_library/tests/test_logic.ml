open Bigarray

let failures = ref 0

let check name ok =
  if not ok then (
    incr failures;
    Printf.printf "FAIL: %s\n" name)

let bytes_of s : Logic.bytes_view =
  Array1.init int8_unsigned c_layout (String.length s) (fun i -> Char.code s.[i])

let floats_of l : Logic.floats_view =
  Array1.of_array float64 c_layout (Array.of_list l)

let () =
  check "add" (Logic.add 2L 3L = 5L);
  check "add wraps" (Logic.add Int64.max_int 1L = Int64.min_int);
  check "fib" (Logic.fib 10 = 55L && Logic.fib 0 = 0L);
  check "fib 93" (Printf.sprintf "%Lu" (Logic.fib 93) = "12200160415121876738");
  check "adler32 abc" (Logic.adler32 (bytes_of "abc") = 0x024D0127);
  check "adler32 of nothing" (Logic.adler32 (bytes_of "") = 1);
  check "word_count"
    (List.map (fun s -> Logic.word_count (bytes_of s)) [ "a b  c"; ""; "  \t\n"; "one" ] = [ 3; 0; 0; 1 ]);
  let out = floats_of [ -1.; -1.; -1. ] in
  check "stats code" (Logic.stats (floats_of [ 1.; 2.; 3. ]) out = 0);
  check "stats" (out.{0} = 1. && out.{1} = 3. && out.{2} = 2.);
  let untouched = floats_of [ -1.; -1.; -1. ] in
  check "stats of nothing" (Logic.stats (floats_of []) untouched = 1 && untouched.{0} = -1.);
  let c = Logic.Counter.create 5L in
  let first = Logic.Counter.next c in
  let second = Logic.Counter.next c in
  let third = Logic.Counter.next c in
  check "counter from 5" ((first, second, third) = (5L, 6L, 7L));
  check "greeting" (Logic.greeting "Ada" = "Hello, Ada!");
  if !failures > 0 then exit 1 else print_endline "all tests passed"
