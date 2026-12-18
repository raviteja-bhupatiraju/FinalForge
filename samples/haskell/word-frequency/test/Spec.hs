module Main (main) where

import Control.Monad (unless)
import qualified Data.Map.Strict as Map
import System.Exit (exitFailure)
import Words

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

main :: IO ()
main = do
  putStrLn "Word frequency"
  let ws = tokenize "The cat. The CAT! Don't panic, the dog's 'quoted' bone."
  results <-
    sequence
      [ check "tokenize lower-cases and drops punctuation" (take 4 ws == ["the", "cat", "the", "cat"])
      , check "tokenize keeps inner apostrophes" ("don't" `elem` ws && "dog's" `elem` ws)
      , check "tokenize trims quote marks" ("quoted" `elem` ws)
      , check "tokenize of nothing" (tokenize " ... !!! " == [])
      , check "frequencies" (Map.lookup "the" (frequencies ws) == Just 3)
      , check "frequencies add up" (sum (Map.elems (frequencies ws)) == length ws)
      , check "topN orders by count then name" (topN 2 (Map.fromList [("b", 2), ("a", 2), ("c", 5)]) == [("c", 5), ("a", 2)])
      , check "bigrams" (Map.lookup ("the", "cat") (bigrams ws) == Just 2)
      , check "anagram families" (anagramFamilies ["listen", "silent", "enlist", "tide", "edit", "word"] == [["edit", "tide"], ["enlist", "listen", "silent"]])
      , check "histogram scales to width" (head (histogram 10 [("a", 20), ("b", 5)]) == "a ########## 20")
      , check "histogram of nothing" (histogram 10 [] == [])
      , check "longest words" (longestWords 2 ["aa", "bbbb", "ccc", "bbbb"] == ["bbbb", "ccc"])
      ]
  unless (and results) exitFailure
