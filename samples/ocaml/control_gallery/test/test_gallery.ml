open Gallery_core

let () =
  assert (List.length (ring_points 8 50 (100, 100)) = 8);
  assert (List.hd (ring_points 4 50 (100, 100)) = (150, 100));
  assert (List.nth (ring_points 4 50 (100, 100)) 1 = (100, 150));
  assert (ring_points 0 50 (0, 0) = []);
  assert (shade 0 8 = 0xFF40);
  assert (shade 7 8 / 0x10000 > shade 1 8 / 0x10000);
  assert (List.hd (multiplication_table 3 4) = [ ""; "1"; "2"; "3" ]);
  assert (List.nth (multiplication_table 4 5) 3 = [ "3"; "3"; "6"; "9"; "12" ]);
  assert (find_ignoring_case "FIND" "Find a word" = Some 0);
  assert (find_ignoring_case "word" "Find a WORD" = Some 7);
  assert (find_ignoring_case "zebra" "Find a word" = None);
  assert (find_ignoring_case "" "x" = None);
  assert (clamp_index 3 (-1) = 0 && clamp_index 3 7 = 2 && clamp_index 3 1 = 1);
  print_endline "gallery: all tests passed"
