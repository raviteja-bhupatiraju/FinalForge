{-# LANGUAGE DataKinds #-}

module Main (main) where

import Control.Monad (unless)
import Matrix
import System.Exit (exitFailure)
import Vec

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

v3 :: Vec ('S ('S ('S 'Z))) Int
v3 = 1 :> 2 :> 3 :> VNil

main :: IO ()
main = do
  putStrLn "Sized vectors"
  let m = (1 :> 2 :> VNil) :> (3 :> 4 :> VNil) :> VNil :: Matrix ('S ('S 'Z)) ('S ('S 'Z)) Int
      two = SS (SS SZ)
  results <-
    sequence
      [ check "head and tail" (vhead v3 == 1 && vtoList (vtail v3) == [2, 3])
      , check "zip" (vtoList (vzip v3 v3) == [(1, 1), (2, 2), (3, 3)])
      , check "append" (vtoList (vappend v3 v3) == [1, 2, 3, 1, 2, 3])
      , check "append length" (vlength (vappend v3 v3) == 6)
      , check "functor and foldable" (sum (fmap (* 10) v3) == 60)
      , check "replicate" (vtoList (vreplicate (SS (SS SZ)) 'z') == "zz")
      , check "safe index" (vindex v3 FZ == 1 && vindex v3 (FS (FS FZ)) == 3)
      , check "equality" (v3 == v3 && v3 /= fmap (+ 1) v3)
      , check "transpose twice is the identity" (toLists (transposeM two (transposeM two m)) == toLists m)
      , check "multiply by identity" (toLists (mulM (SS (SS (SS SZ))) (fmap (fmap (+ 0)) (v3 :> v3 :> VNil)) identity3) == [[1, 2, 3], [1, 2, 3]])
      , check "multiply" (toLists (mulM two m m) == [[7, 10], [15, 22]])
      , check "fromList discovers the length" (case fromList "hello" of SomeVec _ v -> vlength v == 5)
      , check "fromList keeps the order" (case fromList [1 :: Int, 2, 3] of SomeVec _ v -> vtoList v == [1, 2, 3])
      ]
  unless (and results) exitFailure
