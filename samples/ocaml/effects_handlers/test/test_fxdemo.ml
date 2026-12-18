open Fxdemo

let test_console () =
  let n, lines = Console.collect (fun () -> Console.greet_all [ "A"; "B" ]) in
  Alcotest.(check int) "result" 2 n;
  Alcotest.(check (list string))
    "lines"
    [
      "Harbor Foods shipping desk";
      "  hello, A";
      "  hello, B";
      "2 customers greeted";
    ]
    lines

let test_generators () =
  let tree =
    List.fold_left (fun t x -> Gen.insert x t) Gen.Leaf [ 5; 2; 8; 1; 9; 3 ]
  in
  Alcotest.(check (option int)) "first above" (Some 3) (Gen.first_above 2 tree);
  Alcotest.(check (option int)) "none" None (Gen.first_above 100 tree);
  let other =
    List.fold_left (fun t x -> Gen.insert x t) Gen.Leaf [ 1; 2; 3; 5; 8; 9 ]
  in
  Alcotest.(check bool) "same fringe" true (Gen.same_fringe tree other);
  Alcotest.(check bool)
    "different" false
    (Gen.same_fringe tree (Gen.insert 4 other));
  Alcotest.(check (list int))
    "fibs"
    [ 0; 1; 1; 2; 3; 5; 8; 13 ]
    (List.of_seq (Seq.take 8 Gen.fibonacci_seq))

let test_sched () =
  let lines = ref [] in
  Sched.demo ~log:(fun l -> lines := l :: !lines) [ ("a", 2); ("b", 1) ];
  Alcotest.(check (list string))
    "round robin"
    [
      "a        step 1 of 2";
      "b        step 1 of 1";
      "a        step 2 of 2";
      "b is done";
      "a is done";
    ]
    (List.rev !lines)

let test_async () =
  let lines = ref [] in
  let total = Async.stock_report ~log:(fun l -> lines := l :: !lines) () in
  Alcotest.(check int) "total" 173 total;
  let lines = List.rev !lines in
  Alcotest.(check string)
    "finishes at the slowest" "[t=30] total stock: 173"
    (List.nth lines (List.length lines - 1));
  Alcotest.(check string)
    "fastest answers first" "[t=10] coffee warehouse answered: 45"
    (List.nth lines 3)

let test_async_errors () =
  let r =
    Async.run (fun () ->
        let p =
          Async.async (fun () ->
              Async.sleep 5;
              failwith "boom")
        in
        match Async.await p with
        | exception Failure m -> "caught " ^ m
        | _ -> "no error")
  in
  Alcotest.(check string) "exception crosses await" "caught boom" r;
  Alcotest.(check int)
    "sleep advances the clock" 12
    (Async.run (fun () ->
         Async.sleep 5;
         Async.sleep 7;
         Async.now ()))

let () =
  Alcotest.run "fxdemo"
    [
      ( "effects",
        [
          Alcotest.test_case "console" `Quick test_console;
          Alcotest.test_case "generators" `Quick test_generators;
          Alcotest.test_case "scheduler" `Quick test_sched;
          Alcotest.test_case "async" `Quick test_async;
          Alcotest.test_case "async errors" `Quick test_async_errors;
        ] );
    ]
