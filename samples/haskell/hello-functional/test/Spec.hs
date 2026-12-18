module Main (main) where

import Control.Monad (unless)
import Shapes
import System.Exit (exitFailure)

-- | A check prints "name: OK" or "name: FAIL" (the Test Explorer reads this).
check :: String -> Bool -> IO Bool
check name ok = do
  putStrLn ("  " ++ name ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

close :: Double -> Double -> Bool
close a b = abs (a - b) < 1e-9

main :: IO ()
main = do
  putStrLn "Shapes"
  results <-
    sequence
      [ check "rectangle area" (area (Rectangle 3 4) `close` 12)
      , check "circle perimeter" (perimeter (Circle 1) `close` (2 * pi))
      , check "3-4-5 triangle" (area (Triangle 3 4 5) `close` 6)
      , check "a square is described as one" (describe (Rectangle 2 2) == "a square of side 2.0")
      , check "largest of nothing" (largest [] == Nothing)
      , check "safe division" (safeDiv 7 0 == Nothing && safeDiv 7 2 == Just 3)
      ]
  unless (and results) exitFailure
