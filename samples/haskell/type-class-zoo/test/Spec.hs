module Main (main) where

import Containers
import Control.Monad (unless)
import Data.Foldable (toList)
import Shapes
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

near :: Double -> Double -> Bool
near a b = abs (a - b) < 1e-9

main :: IO ()
main = do
  putStrLn "Type classes"
  let t = fromList [4, 1, 3, 2 :: Int]
  results <-
    sequence
      [ check "circle area" (near (area (Circle 1)) pi)
      , check "a square is named square" (name (Rect 2 2) == "square")
      , check "3-4-5 triangle has area 6" (near (area (Triangle 3 4 5)) 6)
      , check "default describe is used" (take 6 (describe (Circle 1)) == "circle")
      , check "overridden describe is used" (take 10 (describe (Triangle 3 4 5)) == "a triangle")
      , check "mixed list total area" (near (totalArea [AnyShape (Rect 1 2), AnyShape (Rect 3 3)]) 11)
      , check "largest of nothing" (fmap name (largest ([] :: [Rect])) == Nothing)
      , check "derived Enum and Bounded" ([minBound .. maxBound] == [Tiny, Small, Medium, Large])
      , check "derived Read" (read "Large" == Large)
      , check "tree folds in sorted order" (toList t == [1, 2, 3, 4])
      , check "fmap keeps shape" (toList (fmap (+ 1) t) == [2, 3, 4, 5])
      , check "functor identity" (fmap id t == t)
      , check "monoid stats" (foldMap stat t == Stats 4 10 (Just 1) (Just 4))
      , check "mempty is neutral" (foldMap stat t <> mempty == foldMap stat t)
      , check "traverse Maybe, success" (fmap toList (traverse Just t) == Just [1, 2, 3, 4])
      , check "traverse Maybe, failure" (traverse (\x -> if x > 3 then Nothing else Just x) t == Nothing)
      , check "rose tree length" (length (Rose 'a' [Rose 'b' [], Rose 'c' [Rose 'd' []]]) == 4)
      ]
  unless (and results) exitFailure
