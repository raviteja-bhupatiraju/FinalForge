open Orders
open Protocol

let test_parse () =
  Alcotest.(check bool) "stock" true (parse "STOCK TEA-GRN" = Stock "TEA-GRN");
  Alcotest.(check bool)
    "order" true
    (parse "  ORDER  OIL-OLV  3 " = Order ("OIL-OLV", 3));
  Alcotest.(check bool)
    "zero" true
    (match parse "ORDER X 0" with Bad _ -> true | _ -> false);
  Alcotest.(check bool)
    "junk" true
    (match parse "HELLO" with Bad _ -> true | _ -> false)

let test_apply () =
  let reply, s, quit = apply initial (Order ("OIL-OLV", 3)) in
  Alcotest.(check string) "ok" "OK OIL-OLV 3 left=2" reply;
  Alcotest.(check bool) "not quitting" false quit;
  let reply, s', _ = apply s (Order ("OIL-OLV", 3)) in
  Alcotest.(check string) "not enough" "ERR out-of-stock OIL-OLV have=2" reply;
  Alcotest.(check bool) "unchanged" true (Store.equal ( = ) s s');
  Alcotest.(check bool)
    "original untouched" true
    (Store.find "OIL-OLV" initial = 5);
  Alcotest.(check string)
    "unknown" "ERR unknown-sku FLOUR"
    (let r, _, _ = apply s (Stock "FLOUR") in
     r);
  Alcotest.(check bool)
    "quit" true
    (let _, _, q = apply s Quit in
     q)

(* The whole thing over real loopback sockets: eight clients want 2 honey each
   with 5 in stock, so exactly two may succeed. *)
let test_no_oversell () =
  Eio_main.run @@ fun env ->
  Eio.Switch.run @@ fun sw ->
  let net = Eio.Stdenv.net env and clock = Eio.Stdenv.clock env in
  let store = ref initial in
  let port = Server.start ~sw ~net store in
  let replies =
    Eio.Fiber.List.map
      (fun _ -> List.hd (Client.run ~net ~clock ~port [ "ORDER HON-WLD 2" ]))
      (List.init 8 Fun.id)
  in
  let ok =
    List.length (List.filter (String.starts_with ~prefix:"OK") replies)
  in
  Alcotest.(check int) "two succeed" 2 ok;
  Alcotest.(check int) "stock left" 1 (Store.find "HON-WLD" !store);
  Alcotest.(check bool)
    "rest refused" true
    (List.for_all
       (fun r ->
         String.starts_with ~prefix:"OK" r
         || String.starts_with ~prefix:"ERR out-of-stock" r)
       replies)

let () =
  Alcotest.run "orders"
    [
      ( "orders",
        [
          Alcotest.test_case "parse" `Quick test_parse;
          Alcotest.test_case "apply" `Quick test_apply;
          Alcotest.test_case "no oversell over TCP" `Quick test_no_oversell;
        ] );
    ]
