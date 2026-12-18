open Harbor
open Inventory

let items =
  match parse_items sample_json with Ok l -> l | Error e -> failwith e

let item_t = Alcotest.testable pp_item equal_item

let test_parse () =
  Alcotest.(check int) "seven items" 7 (List.length items);
  Alcotest.(check item_t)
    "first"
    {
      sku = "TEA-GRN";
      name = "Green tea, 100 g";
      category = Tea;
      price_cents = 650;
      stock = 40;
    }
    (List.hd items);
  Alcotest.(check bool)
    "round trip" true
    (parse_items (to_json_string items) = Ok items);
  let is_error = function Error _ -> true | Ok _ -> false in
  Alcotest.(check bool) "bad json" true (is_error (parse_items "[{"));
  Alcotest.(check bool) "not an array" true (is_error (parse_items "{}"));
  Alcotest.(check bool)
    "bad category" true
    (is_error
       (parse_items
          {|[{"sku":"X","name":"x","category":"toys","price_cents":1,"stock":1}]|}));
  Alcotest.(check bool)
    "missing field" true
    (is_error (parse_items {|[{"sku":"X"}]|}))

let test_queries () =
  Alcotest.(check (list string))
    "tea" [ "TEA-GRN"; "TEA-EGR" ]
    (List.map (fun i -> i.sku) (in_category Tea items));
  Alcotest.(check (list string))
    "low" [ "HON-WLD"; "COF-DEC" ]
    (List.map
       (fun i -> i.sku)
       (low_stock ~threshold:3 items |> sort_by By_stock));
  Alcotest.(check string)
    "priciest" "OIL-OLV" (List.hd (sort_by By_price items)).sku;
  Alcotest.(check int)
    "value"
    ((650 * 40) + (720 * 6) + (1125 * 12) + (1190 * 3) + (1490 * 5) + 0
   + (450 * 25))
    (total_value items);
  Alcotest.(check bool) "find ignores case" true (find "tea-grn" items <> None);
  (* [compare_item] was generated too. *)
  Alcotest.(check bool)
    "derived compare" true
    (compare_item (List.hd items) (List.hd items) = 0)

(* Run the whole CLI in-process, capturing its output. *)
let run_cli argv =
  let b = Buffer.create 256 in
  let err = Buffer.create 64 in
  let cmd = Cli.cmd ~out:(Buffer.add_string b) in
  let code =
    Cmdliner.Cmd.eval
      ~argv:(Array.of_list ("harbor" :: argv))
      ~err:(Format.formatter_of_buffer err)
      cmd
  in
  (code, Buffer.contents b, Buffer.contents err)

let contains sub s =
  let n = String.length sub in
  let rec go i =
    i + n <= String.length s && (String.sub s i n = sub || go (i + 1))
  in
  go 0

let test_cli () =
  let code, out, _ = run_cli [ "list"; "--category"; "tea" ] in
  Alcotest.(check int) "exit 0" 0 code;
  Alcotest.(check bool)
    "has tea" true
    (contains "TEA-GRN" out && not (contains "COF-DRK" out));
  let _, out, _ = run_cli [ "list"; "--sort"; "price"; "--json" ] in
  Alcotest.(check bool)
    "json" true
    (String.starts_with ~prefix:"[" out && contains "\"price_cents\": 1490" out);
  let _, out, _ = run_cli [ "low-stock"; "-t"; "3" ] in
  Alcotest.(check bool) "low" true (contains "2 item(s)" out);
  let _, out, _ = run_cli [ "value"; "-c"; "coffee" ] in
  Alcotest.(check string) "value" "Stock value: $170.70 across 2 products\n" out;
  let _, out, _ = run_cli [ "show"; "oil-olv" ] in
  Alcotest.(check bool) "show" true (contains "Olive oil" out);
  let _, out, _ = run_cli [] in
  Alcotest.(check bool) "default lists" true (contains "SKU" out)

let test_cli_errors () =
  let code, _, err = run_cli [ "show"; "NOPE" ] in
  Alcotest.(check bool) "nonzero" true (code <> 0);
  Alcotest.(check bool)
    "message" true
    (contains "no product with code NOPE" err);
  let code, _, err = run_cli [ "list"; "--category"; "toys" ] in
  Alcotest.(check bool) "bad enum" true (code <> 0 && contains "toys" err);
  let code, _, _ = run_cli [ "list"; "--file"; "/no/such/file.json" ] in
  Alcotest.(check bool) "missing file" true (code <> 0)

let () =
  Alcotest.run "harbor"
    [
      ( "harbor",
        [
          Alcotest.test_case "parse" `Quick test_parse;
          Alcotest.test_case "queries" `Quick test_queries;
          Alcotest.test_case "cli" `Quick test_cli;
          Alcotest.test_case "cli errors" `Quick test_cli_errors;
        ] );
    ]
