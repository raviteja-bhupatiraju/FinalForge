open Json

let doc_t = Alcotest.testable (fun f v -> Fmt.string f (to_compact v)) ( = )
let parsed s = match parse s with Ok v -> v | Error e -> Alcotest.fail e

let test_parse () =
  Alcotest.check doc_t "scalars"
    (Array [ Null; Bool true; Number 1.5; String "x" ])
    (parsed {|[null, true, 1.5, "x"]|});
  Alcotest.check doc_t "object"
    (Object [ ("a", Number 1.); ("b", Array []) ])
    (parsed {| { "a" : 1 , "b" : [ ] } |})

let test_escapes () =
  Alcotest.check doc_t "escapes" (String "a\"b\nc\xc3\xa9")
    (parsed {|"a\"b\ncé"|})

let test_errors () =
  let fails s = match parse s with Error _ -> true | Ok _ -> false in
  Alcotest.(check bool) "trailing comma" true (fails "[1,]");
  Alcotest.(check bool) "unterminated" true (fails {|"abc|});
  Alcotest.(check bool) "extra text" true (fails "1 2");
  Alcotest.(check bool) "empty" true (fails "")

let test_roundtrip () =
  let v = parsed {|{"k": [1, 2.5, {"z": null}], "s": "t\tq"}|} in
  Alcotest.check doc_t "compact" v (parsed (to_compact v));
  Alcotest.check doc_t "pretty" v (parsed (pretty ~width:10 v))

let test_pretty_breaks () =
  let v = parsed {|{"a": [1, 2], "b": "hello"}|} in
  Alcotest.(check string) "fits" {|{"a":[1,2],"b":"hello"}|} (pretty v);
  Alcotest.(check string)
    "breaks" "{\n  \"a\": [1,2],\n  \"b\": \"hello\"\n}" (pretty ~width:20 v)

let test_get () =
  let v = parsed {|{"xs": [{"n": 7}, 8]}|} in
  Alcotest.(check (option doc_t))
    "deep" (Some (Number 7.))
    (get [ "xs"; "0"; "n" ] v);
  Alcotest.(check (option doc_t)) "missing" None (get [ "xs"; "5" ] v);
  Alcotest.(check int) "depth" 3 (depth v)

let () =
  Alcotest.run "json"
    [
      ( "json",
        [
          Alcotest.test_case "parse" `Quick test_parse;
          Alcotest.test_case "escapes" `Quick test_escapes;
          Alcotest.test_case "errors" `Quick test_errors;
          Alcotest.test_case "round trip" `Quick test_roundtrip;
          Alcotest.test_case "pretty breaks" `Quick test_pretty_breaks;
          Alcotest.test_case "get" `Quick test_get;
        ] );
    ]
