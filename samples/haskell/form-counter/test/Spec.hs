module Main (main) where

import Control.Monad (unless)
import Counter
import System.Exit (exitFailure)

-- | A check prints "name: OK" or "name: FAIL" (the Test Explorer reads this).
check :: String -> Bool -> IO Bool
check name ok = do
  putStrLn ("  " ++ name ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

run :: [Msg] -> Model
run = foldl (flip update) initial

main :: IO ()
main = do
  putStrLn "Counter"
  results <-
    sequence
      [ check "starts at zero" (count initial == 0)
      , check "increments" (count (run [Increment, Increment]) == 2)
      , check "decrements below zero" (count (run [Decrement]) == -1)
      , check "undo goes back one change" (count (run [Increment, Increment, Undo]) == 1)
      , check "undo on a fresh model does nothing" (run [Undo] == initial)
      , check "reset of zero is not a change" (run [Reset] == initial)
      , check "undo after reset restores the count" (count (run [Increment, Increment, Reset, Undo]) == 2)
      , check "the view shows the count" (viewCount (view (run [Increment])) == "1")
      , check "undo is disabled until something changed" (not (viewCanUndo (view initial)) && viewCanUndo (view (run [Increment])))
      , check "the history is capped" (length (history (run (replicate 50 Increment))) == 20)
      ]
  unless (and results) exitFailure
