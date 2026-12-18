-- | A tiny parser-combinator library.  A parser is a function from input to
-- a result and the rest of the input; everything else is built from that.
module Parser
  ( Parser
  , runParser
  , satisfy
  , char
  , spaces
  , token
  , symbol
  , number
  , chainl1
  , eof
  ) where

import Control.Applicative
import Data.Char (isDigit, isSpace)

newtype Parser a = Parser {parse :: String -> Maybe (a, String)}

-- | Run a parser: the value and the rest, or 'Nothing'.
runParser :: Parser a -> String -> Maybe (a, String)
runParser = parse

instance Functor Parser where
  fmap f (Parser p) = Parser $ \s -> case p s of
    Nothing -> Nothing
    Just (a, rest) -> Just (f a, rest)

instance Applicative Parser where
  pure a = Parser $ \s -> Just (a, s)
  Parser pf <*> Parser pa = Parser $ \s -> case pf s of
    Nothing -> Nothing
    Just (f, rest) -> case pa rest of
      Nothing -> Nothing
      Just (a, rest') -> Just (f a, rest')

instance Monad Parser where
  Parser p >>= f = Parser $ \s -> case p s of
    Nothing -> Nothing
    Just (a, rest) -> parse (f a) rest

instance Alternative Parser where
  empty = Parser (const Nothing)
  Parser p <|> Parser q = Parser $ \s -> case p s of
    Nothing -> q s
    result -> result

-- | One character that satisfies a test.
satisfy :: (Char -> Bool) -> Parser Char
satisfy ok = Parser $ \s -> case s of
  (c : rest) | ok c -> Just (c, rest)
  _ -> Nothing

char :: Char -> Parser Char
char = satisfy . (==)

spaces :: Parser ()
spaces = () <$ many (satisfy isSpace)

-- | A parser that skips the spaces after it.
token :: Parser a -> Parser a
token p = p <* spaces

symbol :: Char -> Parser Char
symbol = token . char

-- | A non-negative number such as @12@ or @3.25@.
number :: Parser Double
number = token $ do
  whole <- some (satisfy isDigit)
  frac <- optional (char '.' *> some (satisfy isDigit))
  pure (read (whole ++ maybe "" ('.' :) frac))

-- | @chainl1 p op@ parses one or more @p@ separated by @op@, folding to the left:
-- @1 - 2 - 3@ is @(1 - 2) - 3@.
chainl1 :: Parser a -> Parser (a -> a -> a) -> Parser a
chainl1 p op = p >>= rest
  where
    rest a = (do f <- op; b <- p; rest (f a b)) <|> pure a

-- | Succeeds only at the end of the input.
eof :: Parser ()
eof = Parser $ \s -> if null s then Just ((), s) else Nothing
