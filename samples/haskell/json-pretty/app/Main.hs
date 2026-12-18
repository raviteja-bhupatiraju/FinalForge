module Main (main) where

import Json
import JsonParser

-- Harbor Foods order data, as it might arrive from a web service.
input :: String
input =
  "{ \"company\": \"Harbor Foods\", \"orders\": [\
  \ {\"id\": 1001, \"customer\": \"Bayside Deli\", \"paid\": true,\
  \  \"lines\": [{\"item\": \"Smoked trout\", \"kg\": 2.5, \"tags\": [\"fish\", \"smoked\"]},\
  \              {\"item\": \"Rye bread\", \"kg\": 4, \"tags\": []}]},\
  \ {\"id\": 1002, \"customer\": \"Pier \\\"9\\\" Cafe\", \"paid\": false, \"lines\": []} ],\
  \ \"notes\": null }"

main :: IO ()
main = do
  case parseJson input of
    Left err -> putStrLn ("parse error: " ++ err)
    Right doc -> do
      putStrLn "Pretty:"
      putStrLn (pretty doc)
      putStrLn ""
      putStrLn ("Compact is " ++ show (length (render doc)) ++ " characters, nesting depth " ++ show (depth doc))
      putStrLn ("Top-level keys: " ++ unwords (keys doc))
      let ask path = putStrLn ("  " ++ show path ++ " -> " ++ maybe "nothing" render (query path doc))
      putStrLn "Queries:"
      ask [Key "orders", Index 0, Key "customer"]
      ask [Key "orders", Index 0, Key "lines", Index 1, Key "item"]
      ask [Key "orders", Index 5]
      ask [Key "company", Key "oops"]
  putStrLn "Errors are values too:"
  mapM_ (putStrLn . ("  " ++) . either id render . parseJson) ["[1, 2,", "{\"a\" 1}", "tru"]
