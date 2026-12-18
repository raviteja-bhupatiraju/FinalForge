-- | A sudoku solver in about 60 lines of logic.
--
-- The trick is the /list monad/: a computation that returns a LIST of possible answers.
-- In @[... | d <- candidates, ...]@ or in @do d <- candidates; ...@, "choose a digit" means
-- "try them all", an empty list means "this branch failed", and the lists of all the branches are
-- joined for you.  That is backtracking, with no explicit stack and no undo.
module Sudoku
  ( Grid
  , parse
  , render
  , solutions
  , solve
  , candidates
  , isConsistent
  , emptyGrid
  ) where

import Data.Array
import Data.Char (isSpace, digitToInt, intToDigit)
import qualified Data.IntMap.Strict as IM
import Data.List (minimumBy)
import Data.Ord (comparing)

-- | Cells are numbered 0..80, row by row.  A missing cell is empty.
type Grid = IM.IntMap Int

emptyGrid :: Grid
emptyGrid = IM.empty

-- | Parse 81 characters; @.@ or @0@ is an empty cell, white space is ignored.
parse :: String -> Either String Grid
parse text
  | length cs /= 81 = Left ("expected 81 cells, found " ++ show (length cs))
  | otherwise = IM.fromList . concat <$> traverse cell (zip [0 ..] cs)
  where
    cs = filter (not . isSpace) text
    cell (_, c) | c `elem` ".0" = Right []
    cell (i, c) | c `elem` ['1' .. '9'] = Right [(i, digitToInt c)]
    cell (_, c) = Left ("bad character " ++ show c)

-- | Draw with the 3x3 boxes marked.
render :: Grid -> [String]
render g = concatMap row [0 .. 8]
  where
    row r = [rule | r `elem` [3, 6]] ++ [concat [sep c ++ [maybe '.' intToDigit (IM.lookup (r * 9 + c) g)] | c <- [0 .. 8]]]
    sep c = if c `elem` [3, 6] then " | " else if c == 0 then "" else " "
    rule = "------+-------+------"

-- | For each cell, the other cells that must hold different digits: its row, column and box.
peerTable :: Array Int [Int]
peerTable = listArray (0, 80) [[j | j <- [0 .. 80], j /= i, related i j] | i <- [0 .. 80]]
  where
    related i j = row i == row j || col i == col j || box i == box j
    row i = i `div` 9
    col i = i `mod` 9
    box i = (row i `div` 3, col i `div` 3)

-- | The digits that may still go into cell @i@.
candidates :: Grid -> Int -> [Int]
candidates g i = [d | d <- [1 .. 9], d `notElem` used]
  where
    used = [v | j <- peerTable ! i, Just v <- [IM.lookup j g]]

-- | Does the grid break no rule so far?
isConsistent :: Grid -> Bool
isConsistent g = and [IM.lookup j g /= Just v | (i, v) <- IM.toList g, j <- peerTable ! i]

-- | ALL solutions, lazily: ask for the first one with 'head', or two with 'take' 2 to check
-- that a puzzle has a single answer.  Nothing beyond what you ask for is computed.
--
-- Strategy: pick the empty cell with the FEWEST candidates (the most constrained one), and try each.
-- A cell with no candidates gives @[]@: the branch dies by itself.
solutions :: Grid -> [Grid]
solutions g
  | null empties = [g]
  | otherwise = [solved | d <- cs, solved <- solutions (IM.insert cell d g)]
  where
    empties = [i | i <- [0 .. 80], not (IM.member i g)]
    (cell, cs) = minimumBy (comparing (length . snd)) [(i, candidates g i) | i <- empties]

-- | The first solution, if there is one (and the clues are consistent).
solve :: Grid -> Maybe Grid
solve g
  | not (isConsistent g) = Nothing
  | otherwise = case solutions g of
      [] -> Nothing
      (s : _) -> Just s
