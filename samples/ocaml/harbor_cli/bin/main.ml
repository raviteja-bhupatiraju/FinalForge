(* Try it in a terminal:

     dune exec bin/main.exe -- list --category tea --sort price
     dune exec bin/main.exe -- low-stock --threshold 6
     dune exec bin/main.exe -- value --category pantry
     dune exec bin/main.exe -- show oil-olv
     dune exec bin/main.exe -- --help

   Pressing F9 runs it with no arguments, which lists everything. *)

let () = exit (Cmdliner.Cmd.eval (Harbor.Cli.cmd ~out:print_string))
