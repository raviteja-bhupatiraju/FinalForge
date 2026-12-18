module Main (main) where

import Control.Monad (unless)
import Dp
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

main :: IO ()
main = do
  putStrLn "Dynamic programming"
  results <-
    sequence
      [ check "fib small" (map fibMemo [0 .. 10] == [0, 1, 1, 2, 3, 5, 8, 13, 21, 34, 55])
      , check "fib 100" (fibMemo 100 == 354224848179261915075)
      , check "edit distance: kitten/sitting" (editDistance "kitten" "sitting" == 3)
      , check "edit distance: equal and empty" (editDistance "abc" "abc" == 0 && editDistance "" "abc" == 3 && editDistance "abc" "" == 3)
      , check "edit distance is symmetric" (editDistance "sunday" "saturday" == editDistance "saturday" "sunday")
      , check "suggest" (suggest ["shrimp", "oysters"] "shrmp" == Just "shrimp")
      , check "suggest gives up when far" (suggest ["shrimp"] "caviar and champagne" == Nothing)
      , check "lcs" (lcs "AGGTAB" "GXTXAYB" == "GTAB")
      , check "lcs of disjoint strings" (lcs "abc" "xyz" == "")
      , check "knapsack classic" (fst (knapsack 7 [Item "a" 1 1, Item "b" 3 4, Item "c" 4 5, Item "d" 5 7]) == 9)
      , check "knapsack respects capacity" (let (_, xs) = knapsack 20 [Item "a" 10 5, Item "b" 10 5, Item "c" 10 5] in sum (map weight xs) <= 20)
      , check "knapsack value matches items" (let (v, xs) = knapsack 15 [Item "a" 10 7, Item "b" 6 5, Item "c" 6 5] in v == sum (map value xs))
      , check "knapsack with no room" (knapsack 0 [Item "a" 1 1] == (0, []))
      , check "coin ways for a dollar" (coinWays [1, 5, 10, 25, 50] 100 == 292)
      , check "coin ways for 0" (coinWays [1, 2] 0 == 1)
      , check "min coins" (minCoins [1, 5, 10, 25] 63 == Just 6)
      , check "min coins impossible" (minCoins [4, 7] 5 == Nothing)
      ]
  unless (and results) exitFailure
