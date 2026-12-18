-- | A parser written from nothing.  A parser is a function that either fails or
-- returns a result and the rest of the text.  Those few lines of instances at the
-- top are the entire "library"; the grammar below is ordinary code.
module HandParser (parseProgram) where

import Control.Applicative (Alternative (..))
import Data.Char (isAlpha, isAlphaNum, isDigit)
import Lang

newtype Parser a = Parser {runParser :: String -> Either String (a, String)}

instance Functor Parser where
  fmap f (Parser p) = Parser $ \s -> fmap (\(a, r) -> (f a, r)) (p s)

instance Applicative Parser where
  pure a = Parser $ \s -> Right (a, s)
  Parser pf <*> Parser pa = Parser $ \s -> do
    (f, r1) <- pf s
    (a, r2) <- pa r1
    Right (f a, r2)

instance Monad Parser where
  Parser p >>= f = Parser $ \s -> do
    (a, r) <- p s
    runParser (f a) r

instance Alternative Parser where
  empty = Parser $ \_ -> Left "no parse"
  Parser p <|> Parser q = Parser $ \s -> either (const (q s)) Right (p s)

-- | One character that satisfies a test.
satisfy :: String -> (Char -> Bool) -> Parser Char
satisfy what ok = Parser $ \s -> case s of
  (c : cs) | ok c -> Right (c, cs)
  _ -> Left ("expected " ++ what ++ " at " ++ show (take 10 s))

-- | Spaces, tabs and comments, but not newlines (those end statements).
blanks :: Parser ()
blanks = () <$ many (() <$ satisfy "blank" (`elem` " \t") <|> comment)
  where
    comment = () <$ (satisfy "#" (== '#') *> many (satisfy "comment" (/= '\n')))

symbol :: Char -> Parser Char
symbol c = satisfy (show c) (== c) <* blanks

number :: Parser Double
number = do
  whole <- some (satisfy "digit" isDigit)
  frac <- (:) <$> satisfy "." (== '.') <*> some (satisfy "digit" isDigit) <|> pure ""
  blanks
  pure (read (whole ++ frac))

identifier :: Parser String
identifier = ((:) <$> satisfy "letter" isAlpha <*> many (satisfy "letter or digit" (\c -> isAlphaNum c || c == '_'))) <* blanks

-- | Parse one or more @p@, combining them left to right: @1 - 2 - 3@ is @(1 - 2) - 3@.
chainl1 :: Parser a -> Parser (a -> a -> a) -> Parser a
chainl1 p op = p >>= rest
  where
    rest a = (do f <- op; b <- p; rest (f a b)) <|> pure a

-- | The grammar, from loosest to tightest binding:
--
-- > expr  = term  (('+' | '-') term)*
-- > term  = power (('*' | '/') power)*
-- > power = unary ('^' power)?          -- right associative
-- > unary = '-' unary | atom
-- > atom  = number | name | '(' expr ')'
expr, term, power, unary, atom :: Parser Expr
expr = term `chainl1` (Bin Add <$ symbol '+' <|> Bin Sub <$ symbol '-')
term = power `chainl1` (Bin Mul <$ symbol '*' <|> Bin Div <$ symbol '/')
power = do
  base <- unary
  (Bin Pow base <$> (symbol '^' *> power)) <|> pure base
unary = (Neg <$> (symbol '-' *> unary)) <|> atom
atom = Num <$> number <|> Var <$> identifier <|> (symbol '(' *> expr <* symbol ')')

-- | @print e@ or @name = e@.  Both start with a name, so read the name first.
statement :: Parser Stmt
statement = do
  name <- identifier
  if name == "print"
    then Print <$> expr
    else Assign name <$> (symbol '=' *> expr)

-- | Statements are separated by newlines or semicolons (any number of them).
program :: Parser Program
program = separators *> many (statement <* separators1) <* eof
  where
    separators = () <$ many (satisfy "separator" (`elem` ";\n") <* blanks)
    separators1 = (() <$ some (satisfy "end of statement" (`elem` ";\n") <* blanks)) <|> eof
    eof = Parser $ \s -> if null s then Right ((), "") else Left ("unexpected " ++ show (take 10 s))

parseProgram :: String -> Either String Program
parseProgram src = fst <$> runParser (blanks *> program) src
