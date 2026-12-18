module Main (main) where

import Control.Monad (unless)
import Json
import JsonParser
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check name ok = do
  putStrLn ("  " ++ name ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

samples :: [Json]
samples =
  [ JNull
  , JBool True
  , JNumber 42
  , JNumber (-2.5)
  , JString "line\nbreak and \"quotes\" and \\"
  , JArray []
  , JObject []
  , JArray [JNumber 1, JArray [JNull, JObject [("k", JBool False)]]]
  , JObject [("a", JArray [JString "x"]), ("b", JObject [("c", JNumber 0)])]
  ]

main :: IO ()
main = do
  putStrLn "JSON"
  results <-
    sequence
      [ check "compact output parses back" (all (\j -> parseJson (render j) == Right j) samples)
      , check "pretty output parses back" (all (\j -> parseJson (pretty j) == Right j) samples)
      , check "whole numbers have no .0" (render (JNumber 3) == "3")
      , check "depth" (map depth samples == [0, 0, 0, 0, 0, 1, 1, 3, 2])
      , check "query follows a path" (query [Key "b", Key "c"] (samples !! 8) == Just (JNumber 0))
      , check "query stops at a wrong turn" (query [Key "a", Index 3] (samples !! 8) == Nothing)
      , check "unicode escape" (parseJson "\"\\u0041\"" == Right (JString "A"))
      , check "trailing text is an error" (either (const True) (const False) (parseJson "1 2"))
      , check "unterminated array is an error" (either (const True) (const False) (parseJson "[1,"))
      ]
  unless (and results) exitFailure
