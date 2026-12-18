module Main (main) where

import Data.Monoid (getSum)
import Invoice
import Reader (runReader)
import Writer (execWriter, runWriter)

order :: [(String, Int)]
order = [("Smoked trout", 1850), ("Rye bread", 650), ("Shrimp, 1 kg", 2400)]

main :: IO ()
main = do
  putStrLn "Reader: one Config, never passed by hand"
  mapM_ (putStrLn . ("  " ++)) (runReader (invoice order) defaultConfig)
  putStrLn "Reader: local changes the Config for one computation only"
  mapM_ (putStrLn . ("  " ++)) (runReader (holidayInvoice order) defaultConfig)
  putStrLn "Reader: another config, same code"
  mapM_ (putStrLn . ("  " ++)) (runReader (invoice order) defaultConfig {symbol = "EUR ", taxPercent = 19})

  putStrLn "Writer: a result and a log that builds itself"
  let (g, steps) = runWriter (gcdLog 1071 462)
  putStrLn ("  gcd 1071 462 = " ++ show g)
  mapM_ (putStrLn . ("    " ++)) steps

  putStrLn "Writer with a different Monoid: counting instead of listing"
  putStrLn ("  Collatz 27 takes " ++ show (getSum (execWriter (collatzSteps 27))) ++ " steps")
  let (s, n) = runWriter (countingSum [1 .. 100])
  putStrLn ("  sum [1..100] = " ++ show s ++ " with " ++ show (getSum n) ++ " additions")
