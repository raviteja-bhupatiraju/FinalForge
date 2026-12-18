module Main (main) where

import Control.Monad (unless)
import Machine
import State
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check name ok = do
  putStrLn ("  " ++ name ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

main :: IO ()
main = do
  putStrLn "State"
  results <-
    sequence
      [ check "get and put" (runState (put 5 >> get) (0 :: Int) == (5, 5))
      , check "modify" (snd (runState (modify (+ 1) >> modify (* 2)) (3 :: Int)) == 8)
      , check "stack machine" (runStack program == (Just 5, [1]))
      , check "pop of nothing" (fst (runStack pop) == Nothing)
      , check "same seed, same numbers" (randoms 5 1 == randoms 5 1)
      , check "numbers are below 100" (all (< 100) (randoms 50 99))
      ]
  unless (and results) exitFailure
