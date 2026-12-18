open Typed

let test_eval () =
  Alcotest.(check int) "arith" 17 (eval (Add (Int 5, Mul (Int 3, Int 4))));
  Alcotest.(check bool)
    "logic" true
    (eval (And (Lt (Int 1, Int 2), Not (Eq (Int 1, Int 2)))));
  Alcotest.(check int) "if" 7 (eval (If (Bool false, Int 1, Int 7)));
  Alcotest.(check (pair int bool))
    "pair" (3, true)
    (eval
       (Pair (Fst (Pair (Add (Int 1, Int 2), Bool false)), Not (Bool false))))

let test_simplify () =
  Alcotest.(check string)
    "zero and one" "7"
    (to_string (simplify (Add (Int 0, Mul (Int 1, Int 7)))));
  let e =
    Add (Mul (Int 1, Add (Int 0, Int 5)), If (Bool true, Int 0, Int 99))
  in
  Alcotest.(check string) "folds to 5" "5" (to_string (simplify e));
  Alcotest.(check int) "same value" (eval e) (eval (simplify e));
  Alcotest.(check bool) "smaller" true (size (simplify e) < size e)

let test_check () =
  let ok = Alcotest.(result string string) in
  Alcotest.check ok "int" (Ok "7") (run (UAdd (UInt 3, UInt 4)));
  Alcotest.check ok "bool" (Ok "true") (run (ULt (UInt 3, UInt 4)));
  Alcotest.check ok "bad add" (Error "expected int but found bool")
    (run (UAdd (UInt 1, UBool true)));
  Alcotest.check ok "bad cond" (Error "expected bool but found int")
    (run (UIf (UInt 1, UInt 2, UInt 3)));
  Alcotest.check ok "branches differ" (Error "expected int but found bool")
    (run (UIf (UBool true, UInt 1, UBool false)))

let () =
  Alcotest.run "typed"
    [
      ( "typed",
        [
          Alcotest.test_case "eval" `Quick test_eval;
          Alcotest.test_case "simplify" `Quick test_simplify;
          Alcotest.test_case "check" `Quick test_check;
        ] );
    ]
