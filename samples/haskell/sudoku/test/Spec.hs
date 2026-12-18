module Main (main) where

import Control.Monad (unless)
import qualified Data.IntMap.Strict as IM
import Sudoku
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

easy, hard :: String
easy = "53..7....6..195....98....6.8...6...34..8.3..17...2...6.6....28....419..5....8..79"
hard = "8..........36......7..9.2...5...7.......457.....1...3...1....68..85...1..9....4.."

isSolved :: Grid -> Bool
isSolved g = IM.size g == 81 && isConsistent g

main :: IO ()
main = do
  putStrLn "Sudoku"
  let load = either error id . parse
      e = load easy
      h = load hard
  results <-
    sequence
      [ check "parse counts clues" (IM.size e == 30)
      , check "parse rejects the wrong length" (either (const True) (const False) (parse "123"))
      , check "parse rejects bad characters" (either (const True) (const False) (parse (replicate 80 '.' ++ "x")))
      , check "render has 11 lines" (length (render e) == 11)
      , check "candidates of a cell" (candidates e 2 == [1, 2, 4])
      , check "easy puzzle is solved" (maybe False isSolved (solve e))
      , check "the solution keeps the clues" (maybe False (\s -> all (\(i, v) -> IM.lookup i s == Just v) (IM.toList e)) (solve e))
      , check "known first row of the easy solution" (fmap (take 9 . map snd . IM.toList) (solve e) == Just [5, 3, 4, 6, 7, 8, 9, 1, 2])
      , check "hard puzzle is solved" (maybe False isSolved (solve h))
      , check "easy puzzle has exactly one solution" (length (take 2 (solutions e)) == 1)
      , check "an empty grid has many solutions" (length (take 3 (solutions emptyGrid)) == 3)
      , check "contradicting clues have none" (solve (IM.fromList [(0, 5), (1, 5)]) == Nothing)
      ]
  unless (and results) exitFailure
