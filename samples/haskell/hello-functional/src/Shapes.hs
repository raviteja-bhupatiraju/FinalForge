-- | Shapes: a sum type, pattern matching and a type class.
module Shapes
  ( Shape (..)
  , HasArea (..)
  , describe
  , largest
  , safeDiv
  ) where

import Data.List (maximumBy)
import Data.Ord (comparing)

-- | A shape is one of these cases, and nothing else.
data Shape
  = Circle Double
  | Rectangle Double Double
  | Triangle Double Double Double
  deriving (Show, Eq)

-- | Things that have an area and a perimeter.
class HasArea a where
  area :: a -> Double
  perimeter :: a -> Double

instance HasArea Shape where
  area (Circle r) = pi * r * r
  area (Rectangle w h) = w * h
  area (Triangle a b c) =
    let s = (a + b + c) / 2
     in sqrt (s * (s - a) * (s - b) * (s - c)) -- Heron's formula

  perimeter (Circle r) = 2 * pi * r
  perimeter (Rectangle w h) = 2 * (w + h)
  perimeter (Triangle a b c) = a + b + c

-- | A sentence about a shape.  The compiler warns if a case is missing.
describe :: Shape -> String
describe shape = case shape of
  Circle r -> "a circle of radius " ++ show r
  Rectangle w h
    | w == h -> "a square of side " ++ show w
    | otherwise -> "a " ++ show w ++ " by " ++ show h ++ " rectangle"
  Triangle {} -> "a triangle"

-- | The biggest shape, if there is one: no null, no exception, just 'Maybe'.
largest :: [Shape] -> Maybe Shape
largest [] = Nothing
largest shapes = Just (maximumBy (comparing area) shapes)

-- | Division that cannot crash.
--
-- >>> safeDiv 10 2
-- Just 5
-- >>> safeDiv 1 0
-- Nothing
safeDiv :: Int -> Int -> Maybe Int
safeDiv _ 0 = Nothing
safeDiv a b = Just (a `div` b)
