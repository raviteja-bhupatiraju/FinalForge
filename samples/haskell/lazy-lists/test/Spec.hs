module Main (main) where

import Control.Monad (unless)
import qualified Data.Map as Map
import Knot
import Streams
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

main :: IO ()
main = do
  putStrLn "Lazy lists"
  results <-
    sequence
      [ check "first primes" (take 10 primes == [2, 3, 5, 7, 11, 13, 17, 19, 23, 29])
      , check "1000th prime" (primes !! 999 == 7919)
      , check "isPrime agrees with the list" (filter isPrime [1 .. 50] == takeWhile (< 50) primes)
      , check "fibs" (take 12 fibs == [0, 1, 1, 2, 3, 5, 8, 13, 21, 34, 55, 89])
      , check "fib 90 fits and is right" (fibs !! 90 == 2880067194370816120)
      , check "hamming" (take 15 hamming == [1, 2, 3, 4, 5, 6, 8, 9, 10, 12, 15, 16, 18, 20, 24])
      , check "pascal row 5" (pascal !! 5 == [1, 5, 10, 10, 5, 1])
      , check "collatz 6" (collatz 6 == [6, 3, 10, 5, 16, 8, 4, 2])
      , check "longest collatz below 30" (fst (longestCollatz 30) == 27)
      , check "triangulars" (take 5 triangulars == [1, 3, 6, 10, 15])
      , check "look and say" (take 5 lookAndSay == ["1", "11", "21", "1211", "111221"])
      , check "laziness: head of an infinite list" (head (filter ((> 1000) . (* 3)) [1 ..]) == (334 :: Int))
      , check "repMin" (repMin (Fork (Leaf 4) (Fork (Leaf 2) (Leaf 8))) == Fork (Leaf 2) (Fork (Leaf 2) (Leaf 2)))
      , check "spreadsheet" (evalSheet (Map.fromList [("a", Ref "b"), ("b", Add (Num 1) (Ref "c")), ("c", Num 41)]) == Map.fromList [("a", 42), ("b", 42), ("c", 41)])
      ]
  unless (and results) exitFailure
