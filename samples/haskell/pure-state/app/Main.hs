module Main (main) where

import Machine

main :: IO ()
main = do
  let (top, stack) = runStack program
  putStrLn ("Stack machine: top = " ++ show top ++ ", left on the stack: " ++ show stack)
  putStrLn ("Seed 42:  " ++ show (randoms 8 42))
  putStrLn ("Seed 42:  " ++ show (randoms 8 42) ++ "  (the same: no hidden state)")
  putStrLn ("Seed 7:   " ++ show (randoms 8 7))
