-- | Conway's Game of Life.  A cell lives or dies by counting its eight neighbours:
--
--   * a live cell with 2 or 3 live neighbours survives;
--   * a dead cell with exactly 3 live neighbours is born;
--   * everything else is dead next generation.
--
-- The board is a 'Set' of live cells, so it has no edges and no size: the universe grows
-- with the pattern, and 'step' is an ordinary pure function from one board to the next.
module Life
  ( Cell
  , Board
  , step
  , generations
  , population
  , parse
  , render
  , translate
  , glider
  , blinker
  , block
  , rPentomino
  , gosperGun
  ) where

import qualified Data.Map.Strict as Map
import qualified Data.Set as Set

type Cell = (Int, Int)

type Board = Set.Set Cell

neighbours :: Cell -> [Cell]
neighbours (x, y) = [(x + dx, y + dy) | dx <- [-1, 0, 1], dy <- [-1, 0, 1], (dx, dy) /= (0, 0)]

-- | One generation.  Instead of looking at every cell of an infinite plane, let each live
-- cell "vote" for its neighbours and count the votes.  Only cells with a vote can live.
step :: Board -> Board
step board = Set.fromList [cell | (cell, n) <- Map.toList votes, n == 3 || (n == 2 && cell `Set.member` board)]
  where
    votes = Map.fromListWith (+) [(nb, 1 :: Int) | cell <- Set.toList board, nb <- neighbours cell]

-- | The endless list of generations: the board, then its next, and so on.
generations :: Board -> [Board]
generations = iterate step

population :: Board -> Int
population = Set.size

-- | A picture from text: @O@ is alive, anything else is dead; the top left is (0, 0).
parse :: [String] -> Board
parse rows = Set.fromList [(x, y) | (y, row) <- zip [0 ..] rows, (x, c) <- zip [0 ..] row, c == 'O']

-- | Draw the smallest rectangle containing all live cells.
render :: Board -> [String]
render board
  | Set.null board = ["(empty)"]
  | otherwise = [[if (x, y) `Set.member` board then 'O' else '.' | x <- [x0 .. x1]] | y <- [y0 .. y1]]
  where
    xs = Set.map fst board
    ys = Set.map snd board
    (x0, x1) = (Set.findMin xs, Set.findMax xs)
    (y0, y1) = (Set.findMin ys, Set.findMax ys)

translate :: (Int, Int) -> Board -> Board
translate (dx, dy) = Set.map (\(x, y) -> (x + dx, y + dy))

glider, blinker, block, rPentomino, gosperGun :: Board
glider = parse [".O.", "..O", "OOO"]
blinker = parse ["OOO"]
block = parse ["OO", "OO"]
rPentomino = parse [".OO", "OO.", ".O."]
gosperGun =
  parse
    [ "........................O..........."
    , "......................O.O..........."
    , "............OO......OO............OO"
    , "...........O...O....OO............OO"
    , "OO........O.....O...OO.............."
    , "OO........O...O.OO....O.O..........."
    , "..........O.....O.......O..........."
    , "...........O...O...................."
    , "............OO......................"
    ]
