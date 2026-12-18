open Lambda

let ty text = Toplevel.describe text

let test_types () =
  Alcotest.(check string) "id" "'a -> 'a" (ty "fun x -> x");
  Alcotest.(check string)
    "twice" "('a -> 'a) -> 'a -> 'a"
    (ty "fun f -> fun x -> f (f x)");
  Alcotest.(check string)
    "compose" "('a -> 'b) -> ('c -> 'a) -> 'c -> 'b"
    (ty "fun f -> fun g -> fun x -> f (g x)");
  Alcotest.(check string) "plus" "int -> int" (ty "fun x -> x + 1");
  Alcotest.(check string) "k" "'a -> 'b -> 'a" (ty "fun x -> fun y -> x")

let test_polymorphism () =
  Alcotest.(check string)
    "let-bound id is used at two types" "1 : int"
    (ty "let id = fun x -> x in if id true then id 1 else id 2");
  (* A lambda-bound function is NOT generalized: this is the classic difference. *)
  Alcotest.(check bool)
    "lambda-bound is monomorphic" true
    (String.starts_with ~prefix:"type error"
       (ty "(fun id -> if id true then id 1 else 2) (fun x -> x)"))

let test_run () =
  Alcotest.(check string) "arith" "7 : int" (ty "1 + 2 * 3");
  Alcotest.(check string)
    "fact" "3628800 : int"
    (ty
       "let rec fact = fun n -> if n < 2 then 1 else n * fact (n - 1) in fact \
        10");
  Alcotest.(check string)
    "map" "[1; 4; 9] : int list"
    (ty
       "let rec map = fun f -> fun xs -> if isnil xs then nil else cons (f \
        (head xs)) (map f (tail xs)) in map (fun x -> x * x) (cons 1 (cons 2 \
        (cons 3 nil)))");
  Alcotest.(check string)
    "polymorphic length" "'a list -> int"
    (ty
       "let rec length = fun xs -> if isnil xs then 0 else 1 + length (tail \
        xs) in length")

let test_errors () =
  Alcotest.(check string)
    "occurs"
    "type error: infinite type: a variable would have to contain itself"
    (ty "fun x -> x x");
  Alcotest.(check string)
    "mismatch" "type error: cannot match int with bool" (ty "1 + true");
  Alcotest.(check string) "unbound" "type error: unbound variable g" (ty "g 3");
  Alcotest.(check string)
    "syntax" "syntax error: expected an expression" (ty "(fun x -> ");
  Alcotest.(check bool)
    "branches" true
    (String.starts_with ~prefix:"type error" (ty "if true then 1 else false"))

let () =
  Alcotest.run "lambda"
    [
      ( "lambda",
        [
          Alcotest.test_case "types" `Quick test_types;
          Alcotest.test_case "polymorphism" `Quick test_polymorphism;
          Alcotest.test_case "run" `Quick test_run;
          Alcotest.test_case "errors" `Quick test_errors;
        ] );
    ]
