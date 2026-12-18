let programs =
  [
    "fun x -> x";
    "fun f -> fun x -> f (f x)";
    "fun f -> fun g -> fun x -> f (g x)";
    "1 + 2 * 3";
    "let id = fun x -> x in if id true then id 1 else id 2";
    "let rec fact = fun n -> if n < 2 then 1 else n * fact (n - 1) in fact 10";
    "let rec map = fun f -> fun xs -> if isnil xs then nil else cons (f (head \
     xs)) (map f (tail xs)) in map (fun x -> x * x) (cons 1 (cons 2 (cons 3 \
     nil)))";
    "let rec length = fun xs -> if isnil xs then 0 else 1 + length (tail xs) \
     in length (cons true (cons false nil)) + length (cons 7 nil)";
    "if 1 then 2 else 3";
    "fun x -> x x";
    "1 + true";
    "let f = fun x -> x in g 3";
    "(fun x -> ";
  ]

let () =
  List.iter
    (fun p -> Printf.printf "%s\n    => %s\n\n" p (Lambda.Toplevel.describe p))
    programs
