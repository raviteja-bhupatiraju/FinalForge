open Order

let err_t =
  Alcotest.testable (fun f e -> Fmt.string f (error_to_string e)) ( = )

let total = function Ok (r : receipt) -> r.total | Error _ -> -1

let test_ok () =
  Alcotest.(check int)
    "no coupon"
    ((3 * 650) + (2 * 1125))
    (total (process [ "TEA-GRN x 3"; "COF-DRK x 2" ]));
  Alcotest.(check int)
    "10% off" 3780
    (total (process ~coupon:"HARBOR10" [ "TEA-GRN x 3"; "COF-DRK x 2" ]))

let test_first_error () =
  Alcotest.(check (result int err_t))
    "unknown" (Error (Unknown_sku "XXX"))
    (Result.map
       (fun (r : receipt) -> r.total)
       (process [ "TEA-GRN x 1"; "XXX x 1"; "OIL-OLV x 9" ]));
  Alcotest.(check (result int err_t))
    "malformed" (Error (Malformed "tea"))
    (Result.map (fun (r : receipt) -> r.total) (process [ "tea" ]));
  Alcotest.(check (result int err_t))
    "empty" (Error Empty_order)
    (Result.map (fun (r : receipt) -> r.total) (process []));
  Alcotest.(check (result int err_t))
    "stock"
    (Error (Out_of_stock { sku = "OIL-OLV"; wanted = 9; have = 5 }))
    (Result.map (fun (r : receipt) -> r.total) (process [ "OIL-OLV x 9" ]))

let test_all_errors () =
  match
    process_all ~coupon:"NOPE" [ "XXX x 1"; "TEA-GRN x 100"; "HON-WLD x 1" ]
  with
  | Ok _ -> Alcotest.fail "should fail"
  | Error es ->
      Alcotest.(check (list err_t))
        "all three plus coupon"
        [
          Unknown_sku "XXX";
          Bad_quantity ("TEA-GRN", 100);
          Out_of_stock { sku = "HON-WLD"; wanted = 1; have = 0 };
          Bad_coupon "NOPE";
        ]
        es

let test_option () =
  Alcotest.(check (option (pair int int)))
    "both"
    (Some (650, 1490))
    (unit_price_pair "TEA-GRN" "OIL-OLV");
  Alcotest.(check (option (pair int int)))
    "one missing" None
    (unit_price_pair "TEA-GRN" "NOPE")

let () =
  Alcotest.run "order"
    [
      ( "order",
        [
          Alcotest.test_case "good orders" `Quick test_ok;
          Alcotest.test_case "first error" `Quick test_first_error;
          Alcotest.test_case "all errors" `Quick test_all_errors;
          Alcotest.test_case "option" `Quick test_option;
        ] );
    ]
