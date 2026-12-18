module Main (main) where

import qualified Data.IntMap.Strict as IM
import Sudoku

-- A friendly puzzle.
easy :: String
easy =
  "53..7....6..195....98....6.8...6...34..8.3..17...2...6.6....28....419..5....8..79"

-- Said to be one of the hardest for people (Arto Inkala, 2012).
hard :: String
hard =
  "8..........36......7..9.2...5...7.......457.....1...3...1....68..85...1..9....4.."

-- Not enough clues: many solutions.
open :: String
open =
  "1...............................................................................8"

-- Two 5s in the first row: impossible.
broken :: String
broken =
  "55..7....6..195....98....6.8...6...34..8.3..17...2...6.6....28....419..5....8..79"

show' :: String -> String -> IO ()
show' title text = do
  putStrLn ("== " ++ title)
  case parse text of
    Left err -> putStrLn ("  cannot read it: " ++ err)
    Right g -> do
      mapM_ (putStrLn . ("  " ++)) (render g)
      putStrLn ("  clues: " ++ show (IM.size g) ++ ", consistent: " ++ show (isConsistent g))
      case solve g of
        Nothing -> putStrLn "  no solution"
        Just s -> do
          putStrLn "  solved:"
          mapM_ (putStrLn . ("    " ++)) (render s)
          putStrLn ("  unique: " ++ show (length (take 2 (solutions g)) == 1))
  putStrLn ""

main :: IO ()
main = do
  show' "an easy puzzle" easy
  show' "a very hard puzzle" hard
  show' "too few clues" open
  show' "contradicting clues" broken
  show' "not a sudoku" "12345"
