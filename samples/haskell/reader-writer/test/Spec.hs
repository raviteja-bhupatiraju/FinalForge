module Main (main) where

import Control.Monad (unless)
import Data.Monoid (Sum (..))
import Invoice
import Reader
import System.Exit (exitFailure)
import Writer

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

main :: IO ()
main = do
  putStrLn "Reader and Writer"
  let items = [("a", 1000), ("b", 500)]
  results <-
    sequence
      [ check "ask returns the environment" (runReader ask (7 :: Int) == 7)
      , check "asks picks a part" (runReader (asks fst) (1 :: Int, 'x') == 1)
      , check "local only changes the inside" (runReader ((,) <$> local (+ 1) ask <*> ask) (10 :: Int) == (11, 10))
      , check "monad: environment reaches every step" (runReader (do a <- asks (+ 1); b <- asks (* 2); pure (a + b)) (5 :: Int) == 16)
      , check "invoice total" (last (runReader (invoice items) defaultConfig) == "TOTAL: $16.20")
      , check "holiday discount" (last (runReader (holidayInvoice items) defaultConfig) == "TOTAL: $12.96")
      , check "holiday leaves the config alone" (runReader (holidayInvoice items >> asks discountPercent) defaultConfig == 0)
      , check "gcd" (fst (runWriter (gcdLog 48 18)) == 6)
      , check "gcd log" (execWriter (gcdLog 48 18) == ["48 mod 18 = 12", "18 mod 12 = 6", "12 mod 6 = 0", "6 is the answer"])
      , check "counting" (getSum (execWriter (collatzSteps 6)) == 8)
      , check "writer: pure logs nothing" (execWriter (pure () :: Writer [String] ()) == [])
      , check "writer: associativity of logs" (execWriter (tell "a" >> (tell "b" >> tell "c")) == execWriter ((tell "a" >> tell "b") >> tell "c"))
      ]
  unless (and results) exitFailure
