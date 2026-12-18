(* Glue: text in, "value : type" out.  Type checking happens FIRST, so a
   program that passes cannot get stuck on a type mismatch while running. *)

let analyze (text : string) : (string * string, string) result =
  match Syntax.parse text with
  | Error m -> Error ("syntax error: " ^ m)
  | Ok e -> (
      match Infer.type_of e with
      | Error m -> Error ("type error: " ^ m)
      | Ok ty -> (
          match Eval.run e with
          | Ok v -> Ok (Eval.show v, Infer.show_ty ty)
          | Error m -> Error ("runtime error: " ^ m)))

(* For programs whose result is a function there is nothing to print but the type. *)
let describe text =
  match analyze text with
  | Ok ("<function>", ty) -> ty
  | Ok (v, ty) -> v ^ " : " ^ ty
  | Error m -> m
