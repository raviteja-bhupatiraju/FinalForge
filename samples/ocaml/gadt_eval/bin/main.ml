open Typed

let () =
  (* This tree is typed at compile time.  Try changing [Int 3] to [Bool true]
     below: the editor underlines it before you ever run the program. *)
  let e = If (Lt (Int 3, Add (Int 1, Int 4)), Mul (Int 6, Int 7), Int 0) in
  Printf.printf "%s = %d\n" (to_string e) (eval e);
  let p = Pair (Add (Int 1, Int 2), Not (Eq (Int 1, Int 2))) in
  Printf.printf "%s = (%d, %b)\n" (to_string p) (fst (eval p)) (snd (eval p));
  let messy =
    Add (Mul (Int 1, Add (Int 0, Int 5)), If (Bool true, Int 0, Int 99))
  in
  Printf.printf "\nsimplify %s (size %d)\n     --> %s (size %d)\n"
    (to_string messy) (size messy)
    (to_string (simplify messy))
    (size (simplify messy));
  print_endline "\nUntyped input goes through the checker:";
  let try_it name u =
    match run u with
    | Ok v -> Printf.printf "  %-26s => %s\n" name v
    | Error msg -> Printf.printf "  %-26s => type error: %s\n" name msg
  in
  try_it "1 + 2 * 3" (UAdd (UInt 1, UMul (UInt 2, UInt 3)));
  try_it "if 1 < 2 then 10 else 20"
    (UIf (ULt (UInt 1, UInt 2), UInt 10, UInt 20));
  try_it "1 + true" (UAdd (UInt 1, UBool true));
  try_it "if 1 then 2 else 3" (UIf (UInt 1, UInt 2, UInt 3));
  try_it "if true then 1 else false" (UIf (UBool true, UInt 1, UBool false));
  try_it "not (1 = 1)" (UNot (UEq (UInt 1, UInt 1)))
