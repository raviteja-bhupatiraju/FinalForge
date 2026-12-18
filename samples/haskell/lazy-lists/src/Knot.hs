-- | "Tying the knot": a result that is used while it is still being computed.
-- It sounds like cheating; with laziness it is just a definition that refers to itself.
module Knot
  ( Tree (..)
  , repMin
  , Expr (..)
  , Sheet
  , evalSheet
  ) where

import qualified Data.Map as Map

data Tree = Leaf Int | Fork Tree Tree
  deriving (Show, Eq)

-- | Replace every leaf with the smallest leaf, in ONE pass over the tree.
--
-- The usual way is two passes (find the minimum, then rebuild).  Here @go@ returns
-- both the rebuilt tree and the minimum, and the rebuilt tree uses @m@, the minimum
-- that @go@ has not finished computing yet.  That is fine: building a @Leaf m@ does
-- not look at @m@; it only needs to exist by the time somebody prints it.
repMin :: Tree -> Tree
repMin t = t'
  where
    (t', m) = go t
    go (Leaf x) = (Leaf m, x)
    go (Fork l r) =
      let (l', ml) = go l
          (r', mr) = go r
       in (Fork l' r', min ml mr)

-- | Spreadsheet formulas.
data Expr
  = Num Int
  | Ref String -- ^ the value of another cell
  | Add Expr Expr
  | Mul Expr Expr
  | PercentOf Int Expr -- ^ e.g. 8% of another formula
  | SumOf [String]
  deriving (Show)

type Sheet = Map.Map String Expr

-- | Evaluate every cell.  @results@ is a map whose values are computed from @results@ itself:
-- looking up a cell inside a formula forces that cell, which forces its own references,
-- and so on, in whatever order the dependencies need.  We never sort the cells.
--
-- A cell that depends on itself (directly or not) makes this loop; GHC reports @<<loop>>@.
evalSheet :: Sheet -> Map.Map String Int
evalSheet sheet = results
  where
    results = Map.map eval sheet
    eval (Num n) = n
    eval (Ref c) = results Map.! c
    eval (Add a b) = eval a + eval b
    eval (Mul a b) = eval a * eval b
    eval (PercentOf p e) = eval e * p `div` 100
    eval (SumOf cs) = sum [results Map.! c | c <- cs]
