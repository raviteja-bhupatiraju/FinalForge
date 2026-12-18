-- | Expressions: the tree, the grammar and the evaluator.
module Expr
  ( Expr (..)
  , parseExpr
  , eval
  , calculate
  ) where

import Control.Applicative ((<|>))
import Parser

data Expr
  = Num Double
  | Add Expr Expr
  | Sub Expr Expr
  | Mul Expr Expr
  | Div Expr Expr
  | Neg Expr
  deriving (Show, Eq)

-- expr   = term   (('+' | '-') term)*
-- term   = factor (('*' | '/') factor)*
-- factor = number | '-' factor | '(' expr ')'
expr :: Parser Expr
expr = term `chainl1` (Add <$ symbol '+' <|> Sub <$ symbol '-')

term :: Parser Expr
term = factor `chainl1` (Mul <$ symbol '*' <|> Div <$ symbol '/')

factor :: Parser Expr
factor =
  Num <$> number
    <|> Neg <$> (symbol '-' *> factor)
    <|> symbol '(' *> expr <* symbol ')'

-- | The tree of a whole text, or a message saying where parsing stopped.
parseExpr :: String -> Either String Expr
parseExpr text = case runParser (spaces *> expr <* eof) text of
  Just (e, _) -> Right e
  Nothing -> Left ("cannot read: " ++ show (take 12 text))

-- | Evaluate: division by zero is an error value, not a crash.
eval :: Expr -> Either String Double
eval (Num n) = Right n
eval (Neg e) = negate <$> eval e
eval (Add a b) = (+) <$> eval a <*> eval b
eval (Sub a b) = (-) <$> eval a <*> eval b
eval (Mul a b) = (*) <$> eval a <*> eval b
eval (Div a b) = do
  x <- eval a
  y <- eval b
  if y == 0 then Left "division by zero" else Right (x / y)

-- | Parse and evaluate.
--
-- >>> calculate "2 * (3 + 4)"
-- Right 14.0
calculate :: String -> Either String Double
calculate text = parseExpr text >>= eval
