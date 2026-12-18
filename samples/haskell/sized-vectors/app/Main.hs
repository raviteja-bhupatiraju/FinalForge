{-# LANGUAGE DataKinds #-}

module Main (main) where

import Matrix
import Vec

-- Lengths are inferred: this is a Vec ('S ('S ('S 'Z))) Int.
trout :: Vec ('S ('S ('S 'Z))) Int
trout = 3 :> 5 :> 8 :> VNil

prices :: Vec ('S ('S ('S 'Z))) Int
prices = 1850 :> 650 :> 2400 :> VNil

-- A 2 x 3 matrix times a 3 x 2 matrix.
a :: Matrix ('S ('S 'Z)) ('S ('S ('S 'Z))) Int
a = (1 :> 2 :> 3 :> VNil) :> (4 :> 5 :> 6 :> VNil) :> VNil

b :: Matrix ('S ('S ('S 'Z))) ('S ('S 'Z)) Int
b = (7 :> 8 :> VNil) :> (9 :> 10 :> VNil) :> (11 :> 12 :> VNil) :> VNil

main :: IO ()
main = do
  putStrLn ("vhead trout          = " ++ show (vhead trout))
  putStrLn ("vtail trout          = " ++ show (vtail trout))
  putStrLn ("cost per item        = " ++ show (vtoList (vzipWith (*) trout prices)))
  putStrLn ("total                = " ++ show (sum (vzipWith (*) trout prices)))
  putStrLn ("append (length 3+3)  = " ++ show (vlength (vappend trout prices)))
  putStrLn ("replicate 4 'x'      = " ++ show (vtoList (vreplicate (SS (SS (SS (SS SZ)))) 'x')))
  putStrLn ("index 2              = " ++ show (vindex prices (FS (FS FZ))))
  putStrLn ("fmap and sum         = " ++ show (sum (fmap (* 2) trout)))
  putStrLn ("a * b                = " ++ show (toLists (mulM (SS (SS SZ)) a b)))
  putStrLn ("transpose a          = " ++ show (toLists (transposeM (SS (SS (SS SZ))) a)))
  putStrLn ("a * identity         = " ++ show (toLists (mulM (SS (SS (SS SZ))) a identity3) == toLists a))
  case fromList (words "only known at run time") of
    SomeVec _ v -> putStrLn ("from a list of words: " ++ show (vlength v) ++ " items, " ++ show (vtoList (fmap length v)))
  putStrLn "\nTry in this file: vhead VNil, vzip trout (1 :> VNil), mulM on mismatched shapes."
