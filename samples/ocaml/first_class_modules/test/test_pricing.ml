open Pricing

let cart =
  [
    { sku = "TEA-GRN"; qty = 6; cents = 650 };
    { sku = "COF-DRK"; qty = 3; cents = 1125 };
  ]

let rule name = Option.get (find_rule name)

let test_rules () =
  Alcotest.(check int) "subtotal" 7275 (subtotal cart);
  Alcotest.(check (pair string int))
    "bulk"
    ("10% off 5+ green tea", -390)
    (apply_rule (rule "bulk-tea") cart);
  Alcotest.(check (pair string int))
    "sale" ("20% off COF-DRK", -675)
    (apply_rule (rule "coffee-sale") cart);
  Alcotest.(check int)
    "free delivery" (-500)
    (snd (apply_rule (rule "free-delivery") cart))

let test_total () =
  Alcotest.(check int)
    "all"
    (7275 - 390 - 675)
    (total [ rule "bulk-tea"; rule "coffee-sale" ] cart);
  Alcotest.(check int) "none" 7275 (total [] cart)

let test_custom_rule () =
  let r = percent_off ~sku:"TEA-GRN" ~percent:50 in
  Alcotest.(check int) "half price tea" (-1950) (snd (apply_rule r cart))

let test_formats () =
  Alcotest.(check bool) "unknown" true (format_of_name "xml" = None);
  let csv = Option.get (format_of_name "csv") in
  Alcotest.(check string)
    "csv" "rule,cents\nsubtotal,7275\nTOTAL,7275" (report csv [] cart)

let () =
  Alcotest.run "pricing"
    [
      ( "pricing",
        [
          Alcotest.test_case "rules" `Quick test_rules;
          Alcotest.test_case "total" `Quick test_total;
          Alcotest.test_case "custom rule" `Quick test_custom_rule;
          Alcotest.test_case "formats" `Quick test_formats;
        ] );
    ]
