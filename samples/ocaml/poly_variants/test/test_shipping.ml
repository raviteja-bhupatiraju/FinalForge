open Shipping

let status_t = Alcotest.testable (fun f s -> Fmt.string f (describe s)) ( = )

let test_journey () =
  Alcotest.(check (list status_t))
    "full journey"
    [ `Ordered; `Packed; `Shipped "Bay Freight"; `Out_for_delivery; `Delivered ]
    (journey `Ordered);
  Alcotest.(check (list status_t))
    "final stays" [ `Cancelled ] (journey `Cancelled)

let test_extend () =
  Alcotest.(check string)
    "new tag" "on hold: tax form"
    (describe_ext (`On_hold "tax form"));
  Alcotest.(check string)
    "old tag" "delivered"
    (describe_ext (widen `Delivered))

let test_ship () =
  Alcotest.(check string)
    "ok" "order 1 ships to 12 Dock Street" (ship_message 1);
  Alcotest.(check string) "unpaid" "order 2 is not paid yet" (ship_message 2);
  Alcotest.(check string) "address" "the order has no address" (ship_message 3);
  Alcotest.(check string)
    "heavy" "40 kg is too heavy for the courier" (ship_message 4);
  Alcotest.(check string) "missing" "no order numbered 9" (ship_message 9)

let () =
  Alcotest.run "shipping"
    [
      ( "shipping",
        [
          Alcotest.test_case "journey" `Quick test_journey;
          Alcotest.test_case "extend" `Quick test_extend;
          Alcotest.test_case "ship" `Quick test_ship;
        ] );
    ]
