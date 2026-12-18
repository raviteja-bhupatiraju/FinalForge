-- | The language itself: a syntax tree and an interpreter.  Both parsers produce this.
--
-- A program is a list of statements, separated by newlines or semicolons:
--
-- > # comments run to the end of the line
-- > price = 3 * 18.5
-- > print price + price * 0.08
module Lang
  ( Expr (..)
  , Op (..)
  , Stmt (..)
  , Program
  , run
  , render
  ) where

import qualified Data.Map as Map

data Op = Add | Sub | Mul | Div | Pow
  deriving (Show, Eq)

data Expr
  = Num Double
  | Var String
  | Neg Expr
  | Bin Op Expr Expr
  deriving (Show, Eq)

data Stmt
  = Assign String Expr
  | Print Expr
  deriving (Show, Eq)

type Program = [Stmt]

type Env = Map.Map String Double

evalExpr :: Env -> Expr -> Either String Double
evalExpr _ (Num n) = Right n
evalExpr env (Var v) = maybe (Left ("unknown variable " ++ v)) Right (Map.lookup v env)
evalExpr env (Neg e) = negate <$> evalExpr env e
evalExpr env (Bin op a b) = do
  x <- evalExpr env a
  y <- evalExpr env b
  case op of
    Add -> Right (x + y)
    Sub -> Right (x - y)
    Mul -> Right (x * y)
    Div | y == 0 -> Left "division by zero"
        | otherwise -> Right (x / y)
    Pow -> Right (x ** y)

-- | Run a program; the result is what it printed, or the first error.
run :: Program -> Either String [String]
run = go Map.empty []
  where
    go _ out [] = Right (reverse out)
    go env out (Assign v e : rest) = do
      x <- evalExpr env e
      go (Map.insert v x env) out rest
    go env out (Print e : rest) = do
      x <- evalExpr env e
      go env (render x : out) rest

-- | Whole numbers without ".0"; others with at most 4 decimals.
render :: Double -> String
render x
  | x == fromIntegral r = show r
  | otherwise = show (fromIntegral (round (x * 10000) :: Integer) / 10000 :: Double)
  where
    r = round x :: Integer
