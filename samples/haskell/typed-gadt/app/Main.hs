module Main (main) where

import Surface
import Typed

-- Typed expressions built directly: GHC checks them while you type.
discount :: Expr Int
discount = If (Less (IntE 100) (Add (IntE 60) (IntE 70))) (IntE 15) (IntE 0)

menu :: Expr (Int, Bool)
menu = Pair (Mul (IntE 3) (Add (IntE 1850) (IntE 0))) (Not (Not (BoolE True)))

main :: IO ()
main = do
  putStrLn "Typed expressions (the compiler checks them):"
  putStrLn ("  " ++ pretty discount ++ "  =>  " ++ show (eval discount))
  putStrLn ("  " ++ pretty menu ++ "  =>  " ++ show (eval menu))
  putStrLn ("  optimized: " ++ pretty (optimize menu) ++ "  (size " ++ show (size menu) ++ " -> " ++ show (size (optimize menu)) ++ ")")

  putStrLn "\nUntyped input goes through the checker first:"
  let tryIt u = putStrLn ("  " ++ either ("rejected: " ++) show (run u))
  tryIt (UAdd (UInt 2) (UMul (UInt 3) (UInt 4)))
  tryIt (UIf (ULess (UInt 1) (UInt 2)) (UPair (UInt 1) (UBool True)) (UPair (UInt 0) (UBool False)))
  tryIt (UFst (UPair (UInt 7) (UBool True)))
  tryIt (UAdd (UInt 1) (UBool True))
  tryIt (UIf (UInt 1) (UInt 2) (UInt 3))
  tryIt (UIf (UBool True) (UInt 2) (UBool False))
  tryIt (UFst (UInt 5))
