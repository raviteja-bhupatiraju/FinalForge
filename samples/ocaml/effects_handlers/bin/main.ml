open Fxdemo

let () =
  print_endline "== 1. One program, two handlers ==";
  let n =
    Console.to_stdout (fun () ->
        Console.greet_all [ "Harbor Cafe"; "Quay Deli" ])
  in
  Printf.printf "(returned %d)\n" n;
  let n, lines =
    Console.collect (fun () -> Console.greet_all [ "A"; "B"; "C" ])
  in
  Printf.printf "collected %d lines instead of printing; result %d\n"
    (List.length lines) n;

  print_endline "\n== 2. Generators ==";
  let tree =
    List.fold_left
      (fun t x -> Gen.insert x t)
      Gen.Leaf
      [ 50; 20; 70; 10; 30; 60; 80 ]
  in
  Printf.printf "first tree item above 25: %s\n"
    (match Gen.first_above 25 tree with
    | Some x -> string_of_int x
    | None -> "none");
  Printf.printf "same items, different shape? %b\n"
    (Gen.same_fringe tree
       (List.fold_left
          (fun t x -> Gen.insert x t)
          Gen.Leaf
          [ 10; 20; 30; 50; 60; 70; 80 ]));
  Printf.printf "first 12 Fibonacci numbers: %s\n"
    (String.concat " "
       (List.of_seq (Seq.map string_of_int (Seq.take 12 Gen.fibonacci_seq))));

  print_endline "\n== 3. Cooperative scheduler ==";
  Sched.demo [ ("picker", 3); ("packer", 2); ("loader", 3) ];

  print_endline "\n== 4. async/await with virtual time ==";
  let total = Async.stock_report () in
  Printf.printf "(report returned %d)\n" total
