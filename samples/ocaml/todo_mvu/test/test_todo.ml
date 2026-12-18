open Todo_core

let apply msgs = List.fold_left (fun m msg -> update msg m) init msgs
let add text = [ Draft_changed text; Add ]

let () =
  let m = apply (add "milk" @ add "  " @ add "bread") in
  assert (List.map row m.items = [ "[ ] milk"; "[ ] bread" ]);
  assert (m.draft = "" && m.next_id = 3);
  let m = update (Toggle 1) m in
  assert (List.map row m.items = [ "[x] milk"; "[ ] bread" ]);
  assert (remaining m = 1 && summary m = "1 left");
  assert (List.map row (visible (update (Set_filter Active) m)) = [ "[ ] bread" ]);
  assert (List.map row (visible (update (Set_filter Completed) m)) = [ "[x] milk" ]);
  assert (List.map (fun i -> i.id) (update Clear_completed m).items = [ 2 ]);
  assert (List.length (update (Remove 2) m).items = 1);
  assert (summary init = "Nothing to do" && summary (update (Toggle 2) m) = "All 2 done");
  assert (filter_of_index 1 = Active && filter_of_index 7 = All);
  print_endline "todo: all tests passed"
