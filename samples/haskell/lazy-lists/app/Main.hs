module Main (main) where

import Knot
import qualified Data.Map as Map
import Streams

main :: IO ()
main = do
  putStrLn ("first 15 primes:       " ++ show (take 15 primes))
  putStrLn ("primes between 100-150: " ++ show (takeWhile (< 150) (dropWhile (< 100) primes)))
  putStrLn ("the 1000th prime:      " ++ show (primes !! 999))
  putStrLn ("first 15 Fibonacci:    " ++ show (take 15 fibs))
  putStrLn ("fib 200:              " ++ show (fibs !! 200))
  putStrLn ("first 20 Hamming:      " ++ show (take 20 hamming))
  putStrLn "Pascal's triangle:"
  mapM_ (putStrLn . ("  " ++) . unwords . map show) (take 6 pascal)
  putStrLn ("Collatz 27 takes " ++ show (length (collatz 27)) ++ " steps; below 10000 the longest starts at " ++ show (longestCollatz 10000))
  putStrLn ("triangular numbers:   " ++ show (take 10 triangulars))
  putStrLn ("look and say:         " ++ show (take 7 lookAndSay))

  putStrLn "\nOne-pass repMin:"
  let t = Fork (Fork (Leaf 7) (Leaf 3)) (Fork (Leaf 9) (Leaf 5))
  putStrLn ("  " ++ show t)
  putStrLn ("  " ++ show (repMin t))

  putStrLn "\nA spreadsheet that never sorts its cells:"
  let sheet =
        Map.fromList
          [ ("total", Add (Ref "subtotal") (Ref "tax"))
          , ("tax", PercentOf 8 (Ref "subtotal"))
          , ("subtotal", SumOf ["trout", "shrimp", "rye"])
          , ("trout", Mul (Num 3) (Num 1850))
          , ("shrimp", Mul (Num 2) (Num 2400))
          , ("rye", Num 650)
          ]
  mapM_ (\(k, v) -> putStrLn ("  " ++ k ++ " = " ++ show v)) (Map.toList (evalSheet sheet))
  putStrLn "  (amounts in cents; the cells were listed in no particular order)"
