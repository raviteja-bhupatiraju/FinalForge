module Main (main) where

import Data.List (sortBy)
import Data.Ord (comparing, Down (..))
import Shapes

shapes :: [Shape]
shapes = [Circle 1.5, Rectangle 3 4, Rectangle 2 2, Triangle 3 4 5]

main :: IO ()
main = do
  putStrLn "Shapes, biggest first:"
  mapM_ line (sortBy (comparing (Down . area)) shapes)
  putStrLn ("Total area: " ++ show2 (foldr ((+) . area) 0 shapes))
  putStrLn ("Large ones: " ++ show (length (filter ((> 5) . area) shapes)))
  putStrLn ("Largest: " ++ maybe "none" describe (largest shapes))
  putStrLn ("Largest of nothing: " ++ maybe "none" describe (largest []))
  where
    line s = putStrLn ("  " ++ describe s ++ ": area " ++ show2 (area s))
    show2 x = show (fromIntegral (round (x * 100) :: Int) / 100 :: Double)
