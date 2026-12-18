(* A client: connect, send each command, collect the replies.

   [pause] sleeps between commands so that clients visibly overlap. *)

let run ~net ~clock ~port ?(pause = 0.002) (commands : string list) :
    string list =
  Eio.Net.with_tcp_connect net ~host:"127.0.0.1" ~service:(string_of_int port)
    (fun flow ->
      let reader = Eio.Buf_read.of_flow flow ~max_size:4096 in
      List.map
        (fun cmd ->
          Eio.Time.sleep clock pause;
          Eio.Flow.copy_string (cmd ^ "\n") flow;
          Eio.Buf_read.line reader)
        commands)
