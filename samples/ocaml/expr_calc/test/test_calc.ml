let check input expected =
  match (Calc.calc input, expected) with
  | Ok v, Ok e when Float.abs (v -. e) < 1e-9 -> ()
  | Error m, Error e when m = e -> ()
  | _ -> failwith (Printf.sprintf "calc %S gave an unexpected answer" input)

let () =
  check "1 + 2 * 3" (Ok 7.);
  check "(1 + 2) * 3" (Ok 9.);
  check "-4 * (2 - 5)" (Ok 12.);
  check "7 / 2" (Ok 3.5);
  check "1 / 0" (Error "division by zero");
  check "2 * (3 +" (Error "expected a number or (");
  check "2 $ 3" (Error "unexpected character '$'");
  print_endline "calc: all tests passed"
