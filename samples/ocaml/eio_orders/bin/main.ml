open Orders

(* Four shops all want the last jars of wildflower honey (only 5 in stock). *)
let shops =
  [
    ( "Harbor Cafe",
      [ "STOCK HON-WLD"; "ORDER HON-WLD 2"; "ORDER TEA-GRN 10"; "QUIT" ] );
    ("Quay Deli", [ "ORDER HON-WLD 2"; "ORDER COF-DRK 4"; "QUIT" ]);
    ( "Mill Road Grocer",
      [ "ORDER HON-WLD 2"; "ORDER OIL-OLV 9"; "ORDER OIL-OLV 3"; "QUIT" ] );
    ( "Dock Street Bakery",
      [ "ORDER HON-WLD 2"; "ORDER FLOUR 1"; "oops"; "QUIT" ] );
  ]

let () =
  Eio_main.run @@ fun env ->
  Eio.Switch.run @@ fun sw ->
  let net = Eio.Stdenv.net env and clock = Eio.Stdenv.clock env in
  let store = ref Protocol.initial in
  let port = Server.start ~sw ~net store in
  Printf.printf "Order server listening on 127.0.0.1:%d\n\n" port;
  (* Run all four clients at the same time and wait for all of them. *)
  let results =
    Eio.Fiber.List.map
      (fun (name, cmds) ->
        (name, List.combine cmds (Client.run ~net ~clock ~port cmds)))
      shops
  in
  List.iter
    (fun (name, exchanges) ->
      Printf.printf "%s\n" name;
      List.iter
        (fun (cmd, reply) -> Printf.printf "  > %-18s %s\n" cmd reply)
        exchanges)
    results;
  let report = Client.run ~net ~clock ~port [ "REPORT"; "QUIT" ] in
  Printf.printf "\nFinal: %s\n" (List.hd report)
