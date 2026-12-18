module Main (main) where

import Control.Monad (unless)
import Order
import System.Exit (exitFailure)
import Validation

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

good, bad :: Raw
good = Raw "Bayside Deli" "a@b.example" [("TROUT", "2"), ("RYE", "1")]
bad = Raw "" "nope" [("CAVIAR", "1"), ("RYE", "x")]

main :: IO ()
main = do
  putStrLn "Order validation"
  results <-
    sequence
      [ check "price lookup" (price "RYE" == Just 650 && price "X" == Nothing)
      , check "money" (money 1850 == "$18.50" && money 905 == "$9.05")
      , check "quantity" (quantity "12" == Right 12 && either (const True) (const False) (quantity "abc"))
      , check "good order, first style" (fmap total (validateFirst good) == Right (2 * 1850 + 650))
      , check "good order, both styles agree" (validateFirst good == either (Left . unlines) Right (validateAll good))
      , check "first style stops at the first error" (validateFirst bad == Left "name is empty")
      , check "all errors are collected" (either length (const 0) (validateAll bad) == 4)
      , check "empty order" (validateAll (Raw "x" "a@b.co" []) == Left ["an order needs at least one line"])
      , check "Validation collects" (((,) <$> (Failure "a" :: Validation String Int) <*> (Failure "b" :: Validation String Int)) == Failure "ab")
      , check "Validation success" (((+) <$> Success 1 <*> (Success 2 :: Validation String Int)) == Success 3)
      ]
  unless (and results) exitFailure
