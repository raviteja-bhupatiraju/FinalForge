open Lisp
open Minilisp

let program =
  {|; A tiny Lisp program. Semicolons start comments.
(define (square x) (* x x))
(define (fact n) (if (< n 2) 1 (* n (fact (- n 1)))))
(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))

; Higher-order functions work because functions are values.
(define (map f xs)
  (if (null? xs) (list) (cons (f (car xs)) (map f (cdr xs)))))
(define (range a b) (if (> a b) (list) (cons a (range (+ a 1) b))))

; A closure remembers the n it was made with.
(define (make-adder n) (lambda (x) (+ x n)))
(define add10 (make-adder 10))

(square 12)
(fact 10)
(fib 20)
(map square (range 1 8))
(add10 5)
(map (make-adder 100) (list 1 2 3))
(let ((x 3) (y 4)) (+ (* x x) (* y y)))
|}

let () =
  print_endline "Program results:";
  (match run_program program with
  | Ok vs -> List.iter (fun v -> print_endline ("  " ^ to_string v)) vs
  | Error e -> print_endline ("  error: " ^ e));
  print_endline "\nMistakes get readable messages:";
  List.iter
    (fun src ->
      match run_program src with
      | Ok vs ->
          Printf.printf "  %-22s => %s\n" src
            (to_string (List.nth vs (List.length vs - 1)))
      | Error e -> Printf.printf "  %-22s => %s\n" src e)
    [
      "(+ 1 (* 2 3)";
      "(+ 1 )x )";
      "(foo 1)";
      "(/ 1 0)";
      "(1 2)";
      "((lambda (x) x))";
    ]
