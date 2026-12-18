open Counter_core

let apply msgs = List.fold_left (fun m msg -> update msg m) init msgs

let () =
  assert ((apply [ Increment; Increment ]).count = 2);
  assert ((apply [ Set_step 5; Increment; Decrement; Decrement ]).count = -5);
  assert ((apply [ Set_step 0 ]).step = 1);
  assert ((apply [ Increment; Set_step 3; Reset ]) = { init with step = 3 });
  assert (describe init = "No changes yet");
  assert (describe (apply [ Increment ]) = "1 change, the last one from 0");
  assert (values_seen (apply [ Increment; Increment; Decrement ]) = [ 0; 1; 2; 1 ]);
  (* update is pure: the old model is untouched *)
  let m = apply [ Increment ] in
  ignore (update Increment m);
  assert (m.count = 1);
  print_endline "counter: all tests passed"
