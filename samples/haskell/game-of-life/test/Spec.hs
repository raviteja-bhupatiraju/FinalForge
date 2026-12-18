module Main (main) where

import Control.Monad (unless)
import Life
import qualified Data.Set as Set
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

main :: IO ()
main = do
  putStrLn "Game of Life"
  results <-
    sequence
      [ check "an empty universe stays empty" (step Set.empty == Set.empty)
      , check "a lonely cell dies" (step (parse ["O"]) == Set.empty)
      , check "a block is still" (step block == block)
      , check "a blinker has period 2" (step (step blinker) == blinker && step blinker /= blinker)
      , check "a blinker turns" (render (step blinker) == ["O", "O", "O"])
      , check "a glider moves (1,1) in 4 generations" (generations glider !! 4 == translate (1, 1) glider)
      , check "a glider keeps 5 cells" (all ((== 5) . population) (take 20 (generations glider)))
      , check "parse and render roundtrip" (render (parse ["O.O", ".O."]) == ["O.O", ".O."])
      , check "render of empty" (render Set.empty == ["(empty)"])
      , check "the R-pentomino settles at 116 cells" (population (generations rPentomino !! 1103) == 116 && population (generations rPentomino !! 1500) == 116)
      , check "the gun grows by 5 cells (one glider) per 30 generations" (let g = generations gosperGun in population (g !! 150) - population (g !! 120) == 5)
      ]
  unless (and results) exitFailure
