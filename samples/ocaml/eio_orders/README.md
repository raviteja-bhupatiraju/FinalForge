# Eio: Concurrent Order Server

A small TCP server and several clients, all inside one program, using **Eio** - OCaml 5's direct-style
concurrency library built on effects. Four shops race to buy the last wildflower honey; the server never
sells more than it has.

## Run it

F9 builds and runs `bin/main.ml`: it starts the server on a free local port, runs four clients at once,
and prints each client's conversation plus the final stock. `dune test` includes an eight-client race over
real sockets.

You can also talk to it yourself: add `Eio.Time.sleep clock 60.` to the end of `main.ml`, run it, and use
`nc 127.0.0.1 <port>` from a terminal. Try `REPORT`.

## How to read it

1. `lib/protocol.ml` - **pure**: `parse` and `apply : store -> command -> reply * store * quit`. Stock is an
   immutable `Map`; an order returns a *new* map. All the decisions live here and are tested without I/O.
2. `lib/server.ml` - a fiber per connection. Read how `store := store'` has no waiting point between the
   read and the write, which is why the honey cannot be oversold.
3. `lib/client.ml` - connect, send, read a line per command.
4. `bin/main.ml` - `Eio.Switch.run` (structured concurrency: nothing outlives the block) and
   `Eio.Fiber.List.map` (start all clients, wait for all).

## Try this

* Add a `RESTOCK sku qty` command: change `command`, `parse` and `apply`; the compiler lists what else to update.
* Add `Eio.Time.with_timeout` to `Client.run` so a silent server cannot hang a client.
* Make the server count orders per client and print them when a client leaves.
* Run the server handlers in more than one domain (`Eio.Net.run_server ~additional_domains`) and see what
  breaks without an `Eio.Mutex` or `Atomic` around the store.
