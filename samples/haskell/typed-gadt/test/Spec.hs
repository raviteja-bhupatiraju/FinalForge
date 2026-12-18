module Main (main) where

import Control.Monad (unless)
import Surface
import System.Exit (exitFailure)
import Typed

check' :: String -> Bool -> IO Bool
check' label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

bad :: Untyped -> Bool
bad = either (const True) (const False) . run

main :: IO ()
main = do
  putStrLn "Typed expressions"
  let e = If (Less (IntE 1) (IntE 2)) (Add (IntE 10) (IntE 5)) (IntE 0)
  results <-
    sequence
      [ check' "eval Int" (eval e == 15)
      , check' "eval Bool" (eval (Not (Equal (IntE 3) (IntE 3))) == False)
      , check' "eval pair" (eval (Snd (Pair (IntE 1) (BoolE True))) == True)
      , check' "optimize keeps the meaning" (eval (optimize e) == eval e)
      , check' "optimize shrinks" (size (optimize (Add (IntE 0) (Mul (IntE 1) (IntE 9)))) == 1)
      , check' "optimize double negation" (eval (optimize (Not (Not (BoolE False)))) == False)
      , check' "checker accepts good input" (run (UAdd (UInt 1) (UInt 2)) == Right (VInt 3))
      , check' "checker pairs" (run (UPair (UInt 1) (UBool False)) == Right (VPair (VInt 1) (VBool False)))
      , check' "checker rejects Int + Bool" (bad (UAdd (UInt 1) (UBool True)))
      , check' "checker rejects non-Bool condition" (bad (UIf (UInt 1) (UInt 2) (UInt 3)))
      , check' "checker rejects branch mismatch" (bad (UIf (UBool True) (UInt 1) (UBool False)))
      , check' "checker rejects fst of non-pair" (bad (UFst (UInt 5)))
      , check' "nested ifs are checked too" (run (UIf (UBool False) (UInt 1) (UIf (UBool True) (UInt 2) (UInt 3))) == Right (VInt 2))
      ]
  unless (and results) exitFailure
