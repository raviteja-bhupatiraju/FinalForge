module Main (main) where

import Dp

crates :: [Item]
crates =
  [ Item "smoked trout" 12 90
  , Item "shrimp" 8 60
  , Item "rye bread" 5 25
  , Item "chowder tubs" 15 100
  , Item "oysters" 9 65
  , Item "salt cod" 7 30
  ]

main :: IO ()
main = do
  putStrLn "Memoized Fibonacci (instant instead of never):"
  putStrLn ("  fib 90 = " ++ show (fibMemo 90) ++ ", fib 300 = " ++ show (fibMemo 300))

  putStrLn "\nEdit distance (typos in product names):"
  let names = ["smoked trout", "shrimp", "rye bread", "chowder", "oysters"]
  mapM_
    (\t -> putStrLn ("  " ++ show t ++ " -> " ++ maybe "no suggestion" (\s -> "did you mean " ++ show s ++ "?") (suggest names t)))
    ["smokd trot", "shrmp", "rye bred", "caviar", "oyster"]
  putStrLn ("  kitten -> sitting: " ++ show (editDistance "kitten" "sitting"))

  putStrLn "\nLongest common subsequence:"
  putStrLn ("  AGGTAB vs GXTXAYB: " ++ lcs "AGGTAB" "GXTXAYB")

  putStrLn "\nA truck that carries 30 kg:"
  let (v, taken) = knapsack 30 crates
  putStrLn ("  best value " ++ show v ++ " with " ++ show (map itemName taken) ++ " weighing " ++ show (sum (map weight taken)) ++ " kg")

  putStrLn "\nChange for 1 dollar with 1, 5, 10, 25, 50 cent coins:"
  putStrLn ("  " ++ show (coinWays [1, 5, 10, 25, 50] 100) ++ " ways; fewest coins for 63 cents: " ++ show (minCoins [1, 5, 10, 25] 63))
  putStrLn ("  with only 4 and 7 cent coins, 5 cents: " ++ show (minCoins [4, 7] 5) ++ ", 18 cents: " ++ show (minCoins [4, 7] 18))
