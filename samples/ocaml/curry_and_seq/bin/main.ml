open Fp

let show_list xs = "[" ^ String.concat "; " (List.map string_of_int xs) ^ "]"

let () =
  print_endline "-- currying --";
  Printf.printf "add5 10 = %d, double 21 = %d\n" (add5 10) (double 21);
  Printf.printf "(double >> add5) 10 = %d\n" ((double >> add5) 10);
  Printf.printf "repeat 5 double 1 = %d\n" (repeat 5 double 1);
  print_endline "\n-- folds --";
  Printf.printf "sum = %d, length = %d\n"
    (sum [ 1; 2; 3; 4 ])
    (length [ 'a'; 'b' ]);
  print_endline
    (show_list (map double (filter (fun x -> x mod 2 = 1) [ 1; 2; 3; 4; 5 ])));
  print_endline "\nTop products by revenue:";
  List.iter
    (fun (p, c) -> Printf.printf "  %-18s $%d.%02d\n" p (c / 100) (c mod 100))
    (top_products 3 sales);
  print_endline "\n-- lazy streams --";
  print_endline
    ("first 15 primes:  " ^ show_list (List.of_seq (Seq.take 15 primes)));
  print_endline
    ("first 15 fibs:    " ^ show_list (List.of_seq (Seq.take 15 fibonacci)));
  print_endline
    ("collatz 27 starts " ^ show_list (List.of_seq (Seq.take 12 (collatz 27))));
  Printf.printf "collatz 27 has %d terms\n" (collatz_length 27);
  let n, l = longest_collatz 10_000 in
  Printf.printf "longest Collatz below 10000: start %d with %d terms\n" n l;
  print_endline "\n-- laziness and memoization --";
  let expensive =
    lazy
      (print_endline "  (computing once...)";
       42)
  in
  Printf.printf "first force:  %d\n" (Lazy.force expensive);
  Printf.printf "second force: %d\n" (Lazy.force expensive);
  calls := 0;
  let a = fib_slow 25 in
  let slow_calls = !calls in
  calls := 0;
  let b = fib_fast 25 in
  Printf.printf "fib 25 = %d (slow: %d calls) = %d (memoized: %d calls)\n" a
    slow_calls b !calls
