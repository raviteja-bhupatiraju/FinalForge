{-# LANGUAGE ExistentialQuantification #-}

-- | A type class is a promise: "any type with these functions can join in".
--
-- Unlike an object-oriented base class, the instances are written separately
-- from the types, and a class can describe a /behavior/ (area) rather than a
-- family tree.
module Shapes
  ( Shape (..)
  , Circle (..)
  , Rect (..)
  , Triangle (..)
  , AnyShape (..)
  , Size (..)
  , sizeOf
  , totalArea
  , largest
  ) where

import Data.List (maximumBy)
import Data.Ord (comparing)

-- | The class.  'describe' has a default built from the two required methods,
-- so an instance only has to provide 'area' and 'perimeter' (and may override the rest).
class Shape a where
  area :: a -> Double
  perimeter :: a -> Double
  name :: a -> String
  describe :: a -> String
  describe s = name s ++ " (area " ++ show2 (area s) ++ ", perimeter " ++ show2 (perimeter s) ++ ")"

show2 :: Double -> String
show2 x = show (fromIntegral (round (x * 100) :: Integer) / 100 :: Double)

newtype Circle = Circle Double deriving (Show, Eq)
data Rect = Rect Double Double deriving (Show, Eq)
data Triangle = Triangle Double Double Double deriving (Show, Eq)

instance Shape Circle where
  area (Circle r) = pi * r * r
  perimeter (Circle r) = 2 * pi * r
  name _ = "circle"

instance Shape Rect where
  area (Rect w h) = w * h
  perimeter (Rect w h) = 2 * (w + h)
  name (Rect w h) | w == h = "square"
                  | otherwise = "rectangle"

instance Shape Triangle where
  -- Heron's formula
  area (Triangle a b c) = sqrt (s * (s - a) * (s - b) * (s - c))
    where
      s = (a + b + c) / 2
  perimeter (Triangle a b c) = a + b + c
  name _ = "triangle"
  describe t = "a triangle with sides summing to " ++ show2 (perimeter t) -- overrides the default

-- | A list holds one type, so "a list of different shapes" needs a wrapper.
-- @forall a. Shape a => ...@ says: "some type with a Shape instance, I forget which".
-- All we can do with the contents afterwards is use the class methods, and that is the point.
data AnyShape = forall a. Shape a => AnyShape a

-- | An instance for the wrapper, so lists of 'AnyShape' work with the same functions.
instance Shape AnyShape where
  area (AnyShape s) = area s
  perimeter (AnyShape s) = perimeter s
  name (AnyShape s) = name s
  describe (AnyShape s) = describe s

totalArea :: Shape a => [a] -> Double
totalArea = sum . map area

largest :: Shape a => [a] -> Maybe a
largest [] = Nothing
largest xs = Just (maximumBy (comparing area) xs)

-- | Deriving: the compiler writes the boring instances.  'Ord' follows the order of
-- the constructors, 'Enum' and 'Bounded' give @[minBound .. maxBound]@, and 'Read'
-- parses the text 'Show' prints.
data Size = Tiny | Small | Medium | Large
  deriving (Show, Read, Eq, Ord, Enum, Bounded)

sizeOf :: Shape a => a -> Size
sizeOf s
  | a < 1 = Tiny
  | a < 10 = Small
  | a < 100 = Medium
  | otherwise = Large
  where
    a = area s
