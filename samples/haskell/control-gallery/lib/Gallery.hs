-- | The pure helpers of the control gallery: the maths and text the handlers in @src/Unit1.hs@ use, so they can be
-- tested without a window.  Nothing but @base@.
module Gallery
  ( ringPoints
  , shade
  , multiplicationTable
  , findIgnoringCase
  , clampIndex
  ) where

import Data.Char (toLower)
import Data.List (isPrefixOf, tails)

-- | @ringPoints n radius (cx, cy)@: @n@ points evenly spaced on a circle, the first one to the right of the center.
-- The paint box draws a circle on each.
ringPoints :: Int -> Int -> (Int, Int) -> [(Int, Int)]
ringPoints n radius (cx, cy) =
  [ (cx + round (fromIntegral radius * cos a), cy + round (fromIntegral radius * sin a))
  | k <- [0 .. n - 1]
  , let a = 2 * pi * fromIntegral k / fromIntegral (max 1 n) :: Double
  ]

-- | The color (@0xRRGGBB@) of circle @k@ of @n@: from green to red.
shade :: Int -> Int -> Int
shade k n = t * 0x10000 + (255 - t) * 0x100 + 0x40
  where
    t = 255 * k `div` max 1 n

-- | The cells of a multiplication table with @rows@ x @cols@ cells, header row and column included (cell (0,0) is
-- empty): the string grid is filled from this.
multiplicationTable :: Int -> Int -> [[String]]
multiplicationTable rows cols =
  ("" : [show c | c <- [1 .. cols - 1]])
    : [show r : [show (r * c) | c <- [1 .. cols - 1]] | r <- [1 .. rows - 1]]

-- | The index of the first hit of @needle@ in @hay@, ignoring case; nothing for an empty needle.
findIgnoringCase :: String -> String -> Maybe Int
findIgnoringCase needle hay
  | null needle = Nothing
  | otherwise = case [i | (i, rest) <- zip [0 ..] (tails (lower hay)), lower needle `isPrefixOf` rest] of
      i : _ -> Just i
      [] -> Nothing
  where
    lower = map toLower

-- | @clampIndex n i@: @i@ kept inside @0 .. n - 1@ (a list of names picked by a control's index).
clampIndex :: Int -> Int -> Int
clampIndex n i = max 0 (min (n - 1) i)
