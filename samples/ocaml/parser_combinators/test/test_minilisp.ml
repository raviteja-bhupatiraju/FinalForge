open Lisp
open Minilisp

let eval1 src =
  match run_program src with
  | Ok vs -> to_string (List.nth vs (List.length vs - 1))
  | Error e -> "ERR " ^ e

(* The parser library on its own: an arithmetic grammar in four lines. *)
let arithmetic =
  let open Lisp.Parser in
  let num =
    let+ n = integer in
    n
  in
  let mul =
    let+ _ = symbol '*' in
    ( * )
  in
  let add =
    (let+ _ = symbol '+' in
     ( + ))
    <|> let+ _ = symbol '-' in
        ( - )
  in
  let term = chainl1 num mul in
  let expr = chainl1 term add in
  expr

let test_parser () =
  let ok = Alcotest.(result int string) in
  Alcotest.check ok "precedence" (Ok 7) (Lisp.Parser.run arithmetic "1 + 2 * 3");
  Alcotest.check ok "left assoc" (Ok 0)
    (Lisp.Parser.run arithmetic "10 - 5 - 5");
  Alcotest.check ok "negative" (Ok (-3)) (Lisp.Parser.run arithmetic " -4 + 1 ");
  Alcotest.check ok "error position"
    (Error "line 1, column 8: expected a number")
    (Lisp.Parser.run arithmetic "1 + 2 +");
  Alcotest.check ok "trailing" (Error "line 1, column 3: expected end of input")
    (Lisp.Parser.run arithmetic "1 x")

let test_reader () =
  Alcotest.(check string)
    "nested" "(+ 1 (* 2 -3))"
    (match read_all "(+ 1 ; hi\n (* 2 -3))" with
    | Ok [ v ] -> to_string v
    | _ -> "bad");
  Alcotest.(check bool) "unbalanced" true (Result.is_error (read_all "(1 2"));
  Alcotest.(check string)
    "minus symbol" "(- 5 2)"
    (match read_all "(- 5 2)" with Ok [ v ] -> to_string v | _ -> "bad")

let test_eval () =
  Alcotest.(check string) "arith" "14" (eval1 "(+ 2 (* 3 4))");
  Alcotest.(check string) "if" "10" (eval1 "(if (< 1 2) 10 20)");
  Alcotest.(check string)
    "let" "25"
    (eval1 "(let ((x 3) (y 4)) (+ (* x x) (* y y)))");
  Alcotest.(check string)
    "recursion" "3628800"
    (eval1 "(define (f n) (if (< n 2) 1 (* n (f (- n 1))))) (f 10)");
  Alcotest.(check string)
    "closure" "15"
    (eval1 "(define (adder n) (lambda (x) (+ x n))) ((adder 10) 5)");
  Alcotest.(check string)
    "lists" "(2 4 6)"
    (eval1
       "(define (map f xs) (if (null? xs) (list) (cons (f (car xs)) (map f \
        (cdr xs))))) (map (lambda (x) (* 2 x)) (list 1 2 3))")

let test_errors () =
  Alcotest.(check string)
    "unbound" "ERR runtime: unbound variable foo" (eval1 "(foo 1)");
  Alcotest.(check string)
    "division" "ERR runtime: division by zero" (eval1 "(/ 1 0)");
  Alcotest.(check string)
    "not a function" "ERR runtime: 1 is not a function" (eval1 "(1 2)");
  Alcotest.(check bool)
    "syntax" true
    (String.starts_with ~prefix:"ERR syntax:" (eval1 "(+ 1"))

let () =
  Alcotest.run "minilisp"
    [
      ( "minilisp",
        [
          Alcotest.test_case "parser library" `Quick test_parser;
          Alcotest.test_case "reader" `Quick test_reader;
          Alcotest.test_case "evaluator" `Quick test_eval;
          Alcotest.test_case "errors" `Quick test_errors;
        ] );
    ]
