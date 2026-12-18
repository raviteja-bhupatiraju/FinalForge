module Main (main) where

import qualified Data.Map as M
import Interp

showVars :: Store -> String
showVars s = show (M.toList (vars s)) ++ " after " ++ show (steps s) ++ " steps"

main :: IO ()
main = do
  putStrLn "A program that works (tracing on):"
  let ((r, store), out) = runKeepAll defaultConfig {tracing = True} countdown
  mapM_ (putStrLn . ("  " ++)) out
  putStrLn ("  result: " ++ either show (const "ok") r ++ ", " ++ showVars store)

  putStrLn "\nThe same failing program on three stacks (division by zero):"
  putStrLn "  1. state under Except, Writer at the bottom (runKeepLog):"
  let (a, aLog) = runKeepLog defaultConfig broken
  putStrLn ("       result " ++ either show (const "ok") a ++ "; state: LOST; log: " ++ show aLog)
  putStrLn "  2. Except on top of State (runKeepAll):"
  let ((b, bStore), bLog) = runKeepAll defaultConfig broken
  putStrLn ("       result " ++ either show (const "ok") b ++ "; state: " ++ showVars bStore ++ "; log: " ++ show bLog)
  putStrLn "  3. Writer on Either (runKeepNothing):"
  putStrLn ("       result " ++ either show (const "ok") (runKeepNothing defaultConfig broken) ++ "; state and log: LOST")

  putStrLn "\nA loop that never ends, stopped by the Reader's step limit:"
  let ((c, cStore), _) = runKeepAll defaultConfig {stepLimit = 50} forever
  putStrLn ("  " ++ either show (const "ok") c ++ ", " ++ showVars cStore)
