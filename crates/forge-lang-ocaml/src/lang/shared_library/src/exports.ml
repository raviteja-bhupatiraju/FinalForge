(* The bridge to C: registers the functions of Logic under the names stubs.c looks up with
   caml_named_value. Runs when the runtime starts ($ID_init calls caml_startup). Counters
   live in a table; the C side only holds the integer key of its handle. *)

let counters : (int, Logic.Counter.t) Hashtbl.t = Hashtbl.create 16
let last_counter = ref 0

let counter_new start =
  incr last_counter;
  Hashtbl.replace counters !last_counter (Logic.Counter.create start);
  !last_counter

let counter_next id =
  match Hashtbl.find_opt counters id with Some c -> Logic.Counter.next c | None -> 0L

let counter_free id = Hashtbl.remove counters id

let () =
  Callback.register "$ID_version" (fun () -> Logic.version);
  Callback.register "$ID_add" Logic.add;
  Callback.register "$ID_fib" Logic.fib;
  Callback.register "$ID_checksum" Logic.adler32;
  Callback.register "$ID_word_count" Logic.word_count;
  Callback.register "$ID_stats" Logic.stats;
  Callback.register "$ID_counter_new" counter_new;
  Callback.register "$ID_counter_next" counter_next;
  Callback.register "$ID_counter_free" counter_free;
  Callback.register "$ID_greet" Logic.greeting
