module Main (main) where

import Control.Monad (unless)
import System.Exit (exitFailure)
import Todo

-- | A check prints "name: OK" or "name: FAIL" (the Test Explorer reads this).
check :: String -> Bool -> IO Bool
check name ok = do
  putStrLn ("  " ++ name ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

run :: [Msg] -> Model
run = foldl (flip update) initial

typed :: String -> [Msg]
typed t = [DraftChanged t, Add]

main :: IO ()
main = do
  putStrLn "Todo"
  let two = run (typed "milk" ++ typed "  bread  ")
  results <-
    sequence
      [ check "empty text is not added" (items (run [DraftChanged "   ", Add]) == [])
      , check "adding clears the draft" (draft (run [DraftChanged "milk", Add]) == "")
      , check "text is trimmed" (map itemText (items two) == ["milk", "bread"])
      , check "ids are unique" (map itemId (items two) == [1, 2])
      , check "toggle marks done" (map itemDone (items (update (Toggle 1) two)) == [False, True])
      , check "toggle twice is a no-op" (update (Toggle 0) (update (Toggle 0) two) == two)
      , check "remove drops one row" (map itemText (items (update (Remove 0) two)) == ["bread"])
      , check "clear done keeps open items" (map itemText (items (update ClearDone (update (Toggle 0) two))) == ["bread"])
      , check "the view lists rows" (viewLines (view (update (Toggle 0) two)) == ["[x] milk", "[ ] bread"])
      , check "the status counts" (viewStatus (view (update (Toggle 0) two)) == "1 of 2 done" && viewStatus (view initial) == "Nothing to do")
      , check "buttons follow the model" (not (viewCanAdd (view initial)) && viewCanAdd (view (update (DraftChanged "x") initial)) && not (viewCanClear (view two)))
      ]
  unless (and results) exitFailure
