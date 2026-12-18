module Main (main) where

import Containers
import Data.Foldable (foldl', toList)
import Shapes

main :: IO ()
main = do
  putStrLn "-- A class with a mixed list of shapes"
  let shapes = [AnyShape (Circle 1.5), AnyShape (Rect 3 4), AnyShape (Rect 2 2), AnyShape (Triangle 3 4 5)]
  mapM_ (putStrLn . ("  " ++) . describe) shapes
  putStrLn ("  total area: " ++ show (totalArea shapes))
  putStrLn ("  largest:    " ++ maybe "none" name (largest shapes))
  putStrLn ("  sizes:      " ++ show (map sizeOf shapes))

  putStrLn "-- Deriving Enum, Bounded, Ord, Read"
  putStrLn ("  all sizes: " ++ show [minBound .. maxBound :: Size])
  putStrLn ("  Small < Large: " ++ show (Small < Large) ++ ", read \"Medium\" = " ++ show (read "Medium" :: Size))

  putStrLn "-- Our own tree gets lots of functions for free"
  let t = fromList [5, 2, 8, 1, 9, 3 :: Int]
  putStrLn ("  sorted: " ++ show (toList t))
  putStrLn ("  sum " ++ show (sum t) ++ ", length " ++ show (length t) ++ ", maximum " ++ show (maximum t) ++ ", elem 8: " ++ show (elem 8 t))
  putStrLn ("  doubled: " ++ show (toList (fmap (* 2) t)))
  putStrLn ("  foldMap stat: " ++ show (foldMap stat t))

  putStrLn "-- traverse: one function, many meanings"
  let safeRecip n = if n == 0 then Nothing else Just (1 / fromIntegral n :: Double)
  putStrLn ("  reciprocals of all: " ++ show (fmap toList (traverse safeRecip t)))
  putStrLn ("  ...with a 0 inside: " ++ show (fmap toList (traverse safeRecip (insert 0 t))))
  putStrLn ("  ways to choose x or 10x for each of 3 elements: " ++ show (length (traverse (\x -> [x, x * 10]) (fromList [1, 2, 3 :: Int]))))

  putStrLn "-- A Foldable rose tree (a menu with sub-menus)"
  let menu = Rose "Lunch" [Rose "Soups" [Rose "Chowder" []], Rose "Fish" [Rose "Trout" [], Rose "Shrimp" []]]
  putStrLn ("  " ++ show (length menu) ++ " entries: " ++ unwords (toList menu))
  putStrLn ("  longest name: " ++ foldl' (\a b -> if length b > length a then b else a) "" menu)
