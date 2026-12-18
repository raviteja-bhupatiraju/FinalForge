(* Effects, step 1: a function that can "ask the outside world".

   An EFFECT is like an exception you can resume.  Code calls [perform], the
   nearest HANDLER above it decides what to do, and (unlike an exception) it can
   hand an answer back and let the code carry on where it stopped.

   Here the effect is [Say]: "please show this text".  The code that says things
   does not know whether the text goes to the terminal, a file or a list in a
   test.  Different handlers give different meanings to the same program. *)

open Effect
open Effect.Deep

type _ Effect.t += Say : string -> unit Effect.t

let say s = perform (Say s)

(* The program under test knows nothing about printing. *)
let greet_all names =
  say "Harbor Foods shipping desk";
  List.iter (fun n -> say ("  hello, " ^ n)) names;
  say (Printf.sprintf "%d customers greeted" (List.length names));
  List.length names

(* Handler 1: print to the terminal.  [try_with] runs the function; [effc]
   says which effects we handle.  For [Say s] we print, then [continue k ()]
   resumes the program right after its [say]. *)
let to_stdout f =
  try_with f ()
    {
      effc =
        (fun (type a) (eff : a Effect.t) ->
          match eff with
          | Say s ->
              Some
                (fun (k : (a, _) continuation) ->
                  print_endline s;
                  continue k ())
          | _ -> None);
    }

(* Handler 2: collect the lines in a list, for tests.  Same program, no printing. *)
let collect f =
  let lines = ref [] in
  let result =
    try_with f ()
      {
        effc =
          (fun (type a) (eff : a Effect.t) ->
            match eff with
            | Say s ->
                Some
                  (fun (k : (a, _) continuation) ->
                    lines := s :: !lines;
                    continue k ())
            | _ -> None);
      }
  in
  (result, List.rev !lines)
