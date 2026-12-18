module Main (main) where

import Control.Monad (unless)
import Gallery
import System.Exit (exitFailure)

-- | A check prints "name: OK" or "name: FAIL" (the Test Explorer reads this).
check :: String -> Bool -> IO Bool
check name ok = do
  putStrLn ("  " ++ name ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

main :: IO ()
main = do
  putStrLn "Gallery"
  results <-
    sequence
      [ check "a ring has as many points as asked" (length (ringPoints 8 50 (100, 100)) == 8)
      , check "the first point is right of the center" (head (ringPoints 4 50 (100, 100)) == (150, 100))
      , check "a quarter turn is below it" (ringPoints 4 50 (100, 100) !! 1 == (100, 150))
      , check "no points for none" (null (ringPoints 0 50 (0, 0)))
      , check "shade starts green" (shade 0 8 == 0xFF40)
      , check "shade ends redder" (shade 7 8 `div` 0x10000 > shade 1 8 `div` 0x10000)
      , check "the table has a header row and column" (head (multiplicationTable 3 4) == ["", "1", "2", "3"])
      , check "the table multiplies" (multiplicationTable 4 5 !! 3 == ["3", "3", "6", "9", "12"])
      , check "find ignores case" (findIgnoringCase "FIND" "Find a word" == Just 0 && findIgnoringCase "word" "Find a WORD" == Just 7)
      , check "find reports a miss" (findIgnoringCase "zebra" "Find a word" == Nothing && findIgnoringCase "" "x" == Nothing)
      , check "clamp keeps an index in range" (clampIndex 3 (-1) == 0 && clampIndex 3 7 == 2 && clampIndex 3 1 == 1)
      ]
  unless (and results) exitFailure
