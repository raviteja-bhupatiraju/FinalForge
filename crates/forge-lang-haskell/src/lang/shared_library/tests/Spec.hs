module Main (main) where

import qualified Data.ByteString.Char8 as B
import Control.Monad (unless)
import System.Exit (exitFailure)

import Logic

main :: IO ()
main = do
  counter <- newCounter 5
  firsts <- mapM (const (nextCounter counter)) [1 .. 3 :: Int]
  results <-
    sequence
      [ check "add 2 3" (add 2 3 == 5)
      , check "add wraps" (add maxBound 1 == minBound)
      , check "fib 10" (fib 10 == 55 && fib 0 == 0 && fib 93 == 12200160415121876738)
      , check "adler32 abc" (adler32 (B.pack "abc") == 0x024D0127)
      , check "adler32 of nothing" (adler32 B.empty == 1)
      , check "wordCount" (map (wordCount . B.pack) ["a b  c", "", "  \t\n", "one"] == [3, 0, 0, 1])
      , check "summarize" (summarize [1, 2, 3] == Just (Stats 1 3 2))
      , check "summarize of nothing" (summarize [] == Nothing)
      , check "counter from 5" (firsts == [5, 6, 7])
      , check "greeting" (greeting "Ada" == "Hello, Ada!")
      ]
  unless (and results) exitFailure
  putStrLn "all tests passed"

check :: String -> Bool -> IO Bool
check name ok = do
  unless ok (putStrLn ("FAIL: " ++ name))
  pure ok
