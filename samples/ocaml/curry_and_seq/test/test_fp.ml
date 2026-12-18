open Fp

let ints = Alcotest.(list int)
let first n s = List.of_seq (Seq.take n s)

let test_currying () =
  Alcotest.(check int) "partial" 15 (add5 10);
  Alcotest.(check int) "compose" 25 ((double >> add5) 10);
  Alcotest.(check int) "flip" 7 (flip ( - ) 3 10);
  Alcotest.(check int) "curry/uncurry" 5 (curry (uncurry add) 2 3);
  Alcotest.(check int) "repeat" 32 (repeat 5 double 1)

let test_folds () =
  Alcotest.check ints "map" [ 2; 4; 6 ] (map double [ 1; 2; 3 ]);
  Alcotest.check ints "filter" [ 2; 4 ]
    (filter (fun x -> x mod 2 = 0) [ 1; 2; 3; 4 ]);
  Alcotest.check ints "rev" [ 3; 2; 1 ] (rev [ 1; 2; 3 ]);
  Alcotest.(check int) "sum" 10 (sum [ 1; 2; 3; 4 ])

let test_sales () =
  Alcotest.(check (list (pair string int)))
    "top 2"
    [ ("Dark roast", 7875); ("Green tea", 6500) ]
    (top_products 2 sales)

let test_seq () =
  Alcotest.check ints "primes"
    [ 2; 3; 5; 7; 11; 13; 17; 19; 23; 29 ]
    (first 10 primes);
  Alcotest.check ints "fibs" [ 0; 1; 1; 2; 3; 5; 8; 13 ] (first 8 fibonacci);
  Alcotest.check ints "collatz 6"
    [ 6; 3; 10; 5; 16; 8; 4; 2; 1 ]
    (first 20 (collatz 6));
  Alcotest.(check (pair int int))
    "longest below 30" (27, 112) (longest_collatz 30)

let test_memo () =
  calls := 0;
  let _ = fib_slow 20 in
  let slow = !calls in
  calls := 0;
  Alcotest.(check int) "value" 6765 (fib_fast 20);
  Alcotest.(check bool) "far fewer calls" true (!calls < 50 && slow > 10_000);
  let hits = ref 0 in
  let f =
    memoize (fun x ->
        incr hits;
        x * x)
  in
  ignore (f 4, f 4, f 4);
  Alcotest.(check int) "computed once" 1 !hits

let () =
  Alcotest.run "fp"
    [
      ( "fp",
        [
          Alcotest.test_case "currying" `Quick test_currying;
          Alcotest.test_case "folds" `Quick test_folds;
          Alcotest.test_case "sales" `Quick test_sales;
          Alcotest.test_case "seq" `Quick test_seq;
          Alcotest.test_case "memo" `Quick test_memo;
        ] );
    ]
