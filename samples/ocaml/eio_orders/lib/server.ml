(* The server: one fiber per connection.

   Eio runs many FIBERS (lightweight tasks) on one domain and switches between
   them only when one waits for I/O or sleeps.  That makes sharing easy to
   reason about: between two points that can wait, nothing else runs.  In
   [handle], reading the store and writing it back have no wait in between, so
   two clients can never both buy the last jar of honey.

   (With several DOMAINS this would need an Atomic or an Eio.Mutex; see the
   Parallel Map-Reduce sample.) *)

let handle (store : int Protocol.Store.t ref) flow _client_addr =
  let reader = Eio.Buf_read.of_flow flow ~max_size:4096 in
  let rec loop () =
    match Eio.Buf_read.line reader with
    | exception End_of_file -> ()
    | line ->
        let reply, store', quit = Protocol.apply !store (Protocol.parse line) in
        store := store';
        Eio.Flow.copy_string (reply ^ "\n") flow;
        if not quit then loop ()
  in
  loop ()

(* Start listening on a free local port and serve in a background fiber that
   is cancelled when [sw] ends.  Returns the port. *)
let start ~sw ~net store =
  let socket =
    Eio.Net.listen ~sw ~backlog:16 ~reuse_addr:true net
      (`Tcp (Eio.Net.Ipaddr.V4.loopback, 0))
  in
  let port =
    match Eio.Net.listening_addr socket with
    | `Tcp (_, p) -> p
    | `Unix _ -> failwith "unexpected unix socket"
  in
  Eio.Fiber.fork_daemon ~sw (fun () ->
      Eio.Net.run_server socket (handle store) ~on_error:(fun e ->
          Eio.traceln "connection error: %a" Fmt.exn e));
  port
