-- | Dynamic programming is "solve small problems once and reuse the answers".  In an imperative
-- language you fill a table in the right order with loops.  In Haskell you write what each
-- cell IS, in terms of other cells, and laziness evaluates only what is needed, in whatever
-- order the dependencies demand.  The table refers to itself:
--
-- > table = array bounds [ (index, cell index) | index <- indices ]
-- >   where cell i = ... table ! (somewhere else) ...
module Dp
  ( fibMemo
  , editDistance
  , suggest
  , lcs
  , knapsack
  , Item (..)
  , coinWays
  , minCoins
  ) where

import Data.Array
import Data.List (minimumBy)
import Data.Maybe (catMaybes)
import Data.Ord (comparing)

-- | Fibonacci with a memo list: element @n@ is computed once, on first use, then shared.
-- Without the list, @fib n = fib (n-1) + fib (n-2)@ takes exponential time.
fibMemo :: Int -> Integer
fibMemo n = memo !! n
  where
    memo = map fib [0 ..]
    fib 0 = 0
    fib 1 = 1
    fib i = memo !! (i - 1) + memo !! (i - 2)

-- | Fewest single-character edits (insert, delete, change) turning one string into another.
-- Cell @(i, j)@ is the distance between the first @i@ letters of @a@ and the first @j@ of @b@.
editDistance :: String -> String -> Int
editDistance a b = table ! (m, n)
  where
    m = length a
    n = length b
    as = listArray (1, m) a
    bs = listArray (1, n) b
    table = array ((0, 0), (m, n)) [((i, j), cell i j) | i <- [0 .. m], j <- [0 .. n]] :: Array (Int, Int) Int
    cell i 0 = i
    cell 0 j = j
    cell i j =
      minimum
        [ table ! (i - 1, j) + 1 -- delete
        , table ! (i, j - 1) + 1 -- insert
        , table ! (i - 1, j - 1) + (if as ! i == bs ! j then 0 else 1) -- keep or change
        ]

-- | "Did you mean...?": the closest names from a list, if they are close enough.
suggest :: [String] -> String -> Maybe String
suggest names typed
  | null names = Nothing
  | dist <= 3 = Just best
  | otherwise = Nothing
  where
    (dist, best) = minimumBy (comparing fst) [(editDistance typed name, name) | name <- names]

-- | A longest common subsequence (letters in the same order, not necessarily next to each other).
lcs :: String -> String -> String
lcs a b = walk 0 0
  where
    m = length a
    n = length b
    as = listArray (0, m - 1) a
    bs = listArray (0, n - 1) b
    -- len ! (i, j): length of the LCS of the suffixes starting at i and j
    len = array ((0, 0), (m, n)) [((i, j), cell i j) | i <- [0 .. m], j <- [0 .. n]] :: Array (Int, Int) Int
    cell i j
      | i == m || j == n = 0
      | as ! i == bs ! j = 1 + len ! (i + 1, j + 1)
      | otherwise = max (len ! (i + 1, j)) (len ! (i, j + 1))
    -- walk the finished table to rebuild the actual subsequence
    walk i j
      | i == m || j == n = []
      | as ! i == bs ! j = as ! i : walk (i + 1) (j + 1)
      | len ! (i + 1, j) >= len ! (i, j + 1) = walk (i + 1) j
      | otherwise = walk i (j + 1)

data Item = Item {itemName :: String, weight :: Int, value :: Int}
  deriving (Show, Eq)

-- | 0/1 knapsack: the most valuable set of items that fits in the capacity (each item once).
-- Returns the best value and the items taken.
knapsack :: Int -> [Item] -> (Int, [Item])
knapsack capacity items = (best ! (n, capacity), reverse (pick n capacity))
  where
    n = length items
    its = listArray (1, n) items
    best = array ((0, 0), (n, capacity)) [((i, w), cell i w) | i <- [0 .. n], w <- [0 .. capacity]] :: Array (Int, Int) Int
    cell 0 _ = 0
    cell i w
      | weight it > w = skip
      | otherwise = max skip (value it + best ! (i - 1, w - weight it))
      where
        it = its ! i
        skip = best ! (i - 1, w)
    -- walk back: item i was taken exactly when taking it is what made the cell bigger
    pick 0 _ = []
    pick i w
      | best ! (i, w) == best ! (i - 1, w) = pick (i - 1) w
      | otherwise = its ! i : pick (i - 1) (w - weight (its ! i))

-- | In how many ways can an amount be paid with these coins (order does not matter)?
coinWays :: [Int] -> Int -> Integer
coinWays coins amount = table ! (k, amount)
  where
    k = length coins
    cs = listArray (1, k) coins
    table = array ((0, 0), (k, amount)) [((i, a), cell i a) | i <- [0 .. k], a <- [0 .. amount]] :: Array (Int, Int) Integer
    cell _ 0 = 1
    cell 0 _ = 0
    cell i a
      | c > a = table ! (i - 1, a)
      | otherwise = table ! (i - 1, a) + table ! (i, a - c)
      where
        c = cs ! i

-- | The fewest coins that make the amount, if any way exists.
minCoins :: [Int] -> Int -> Maybe Int
minCoins coins amount = table ! amount
  where
    table = listArray (0, amount) (map cell [0 .. amount]) :: Array Int (Maybe Int)
    cell 0 = Just 0
    cell a = case catMaybes [(+ 1) <$> table ! (a - c) | c <- coins, c <= a] of
      [] -> Nothing
      options -> Just (minimum options)
