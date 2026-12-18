open Monads

let test_state () =
  let t = Node (Node (Leaf, 'a', Leaf), 'b', Node (Leaf, 'c', Leaf)) in
  let labelled, next = Counter.run (label t) 0 in
  Alcotest.(check (list (pair int char)))
    "in-order numbers"
    [ (0, 'a'); (1, 'b'); (2, 'c') ]
    (to_list labelled);
  Alcotest.(check int) "final state" 3 next;
  Alcotest.(check (list int))
    "map_m threads state" [ 5; 6; 7 ]
    (Counter.eval (Counter.map_m (fun () -> fresh) [ (); (); () ]) 5)

let test_rpn () =
  Alcotest.(check (option int)) "add" (Some 7) (rpn "3 4 +");
  Alcotest.(check (option int)) "longer" (Some 14) (rpn "5 1 2 + 4 * + 3 -");
  Alcotest.(check (option int)) "leftover" None (rpn "2 3");
  Alcotest.(check (option int)) "empty" None (rpn "")

let cfg = { tax_percent = 10; currency = "USD"; member = false }

let test_reader () =
  Alcotest.(check (list string))
    "guest"
    [ "USD 11.00"; "USD 22.00" ]
    (Pricing.run (invoice [ 1000; 2000 ]) cfg);
  Alcotest.(check (list string))
    "member" [ "USD 9.90" ]
    (Pricing.run (invoice [ 1000 ]) { cfg with member = true });
  Alcotest.(check (list string))
    "local" [ "USD 10.00" ]
    (Pricing.run
       (Pricing.local (fun c -> { c with tax_percent = 0 }) (invoice [ 1000 ]))
       cfg)

let test_writer () =
  let g, steps = Log.run (gcd 48 18) in
  Alcotest.(check int) "gcd" 6 g;
  Alcotest.(check (list string))
    "log"
    [
      "gcd 48 18 = gcd 18 12";
      "gcd 18 12 = gcd 12 6";
      "gcd 12 6 = gcd 6 0";
      "6 is the answer";
    ]
    steps;
  Alcotest.(check int) "collatz length" 8 (fst (Log.run (collatz 6)))

(* The three monad laws, checked on examples.  Any [return]/[bind] that obeys
   them behaves predictably with [let*]. *)
let test_laws () =
  let open Counter in
  let f x = fun s -> (x * 2, s + 1) and g x = fun s -> (x + 1, s * 3) in
  let m = fun s -> (10, s + 100) in
  Alcotest.(check (pair int int)) "left identity" (f 4 7) (bind (return 4) f 7);
  Alcotest.(check (pair int int)) "right identity" (m 7) (bind m return 7);
  Alcotest.(check (pair int int))
    "associativity"
    (bind (bind m f) g 7)
    (bind m (fun x -> bind (f x) g) 7)

let () =
  Alcotest.run "monads"
    [
      ( "monads",
        [
          Alcotest.test_case "state" `Quick test_state;
          Alcotest.test_case "rpn" `Quick test_rpn;
          Alcotest.test_case "reader" `Quick test_reader;
          Alcotest.test_case "writer" `Quick test_writer;
          Alcotest.test_case "laws" `Quick test_laws;
        ] );
    ]
