-- | A JSON parser written from scratch.
--
-- A parser here is a function from the text still to read to either an error or
-- a result plus the text left over.  Everything else is gluing such functions
-- together with 'Functor', 'Applicative' and 'Monad' instances (see the
-- "Expression Evaluator" sample for the same idea explained step by step).
module JsonParser (parseJson) where

import Control.Applicative (Alternative (..))
import Data.Char (chr, isDigit, isHexDigit, isSpace)
import Json

newtype Parser a = Parser {runParser :: String -> Either String (a, String)}

instance Functor Parser where
  fmap f (Parser p) = Parser $ \s -> case p s of
    Left e -> Left e
    Right (a, rest) -> Right (f a, rest)

instance Applicative Parser where
  pure a = Parser $ \s -> Right (a, s)
  Parser pf <*> Parser pa = Parser $ \s -> case pf s of
    Left e -> Left e
    Right (f, rest) -> case pa rest of
      Left e -> Left e
      Right (a, rest') -> Right (f a, rest')

instance Monad Parser where
  Parser p >>= f = Parser $ \s -> case p s of
    Left e -> Left e
    Right (a, rest) -> runParser (f a) rest

-- | @p <|> q@ tries @p@ and, if it fails, @q@ on the same input.
instance Alternative Parser where
  empty = failWith "no alternative"
  Parser p <|> Parser q = Parser $ \s -> either (const (q s)) Right (p s)

failWith :: String -> Parser a
failWith msg = Parser $ \s -> Left (msg ++ " at " ++ describe s)
  where
    describe "" = "end of input"
    describe rest = show (take 12 rest)

satisfy :: String -> (Char -> Bool) -> Parser Char
satisfy what ok = Parser $ \s -> case s of
  (c : cs) | ok c -> Right (c, cs)
  _ -> runParser (failWith ("expected " ++ what)) s

char :: Char -> Parser Char
char c = satisfy (show c) (== c)

string :: String -> Parser String
string = traverse char

spaces :: Parser ()
spaces = () <$ many (satisfy "space" isSpace)

-- | Run a parser, then skip the white space after it.
token :: Parser a -> Parser a
token p = p <* spaces

-- | Parse a whole document; anything left over is an error.
parseJson :: String -> Either String Json
parseJson s = case runParser (spaces *> value <* eof) s of
  Left e -> Left e
  Right (j, _) -> Right j
  where
    eof = Parser $ \rest -> if null rest then Right ((), "") else runParser (failWith "unexpected text") rest

value :: Parser Json
value =
  token $
    JNull <$ string "null"
      <|> JBool True <$ string "true"
      <|> JBool False <$ string "false"
      <|> JNumber <$> number
      <|> JString <$> stringLit
      <|> JArray <$> (token (char '[') *> sepBy value (token (char ',')) <* char ']')
      <|> JObject <$> (token (char '{') *> sepBy member (token (char ',')) <* char '}')
  where
    member = do
      k <- token stringLit
      _ <- token (char ':')
      v <- value
      pure (k, v)

-- | Zero or more @p@ separated by @sep@.
sepBy :: Parser a -> Parser b -> Parser [a]
sepBy p sep = ((:) <$> p <*> many (sep *> p)) <|> pure []

number :: Parser Double
number = do
  txt <- some (satisfy "number" (\c -> isDigit c || c `elem` "-+.eE"))
  case reads txt of
    [(d, "")] -> pure d
    _ -> failWith ("bad number " ++ show txt)

stringLit :: Parser String
stringLit = char '"' *> many piece <* char '"'
  where
    piece = (char '\\' *> escape) <|> satisfy "string character" (\c -> c /= '"' && c /= '\\')
    escape =
      '"' <$ char '"'
        <|> '\\' <$ char '\\'
        <|> '/' <$ char '/'
        <|> '\n' <$ char 'n'
        <|> '\t' <$ char 't'
        <|> '\r' <$ char 'r'
        <|> (char 'u' *> unicode)
    unicode = do
      ds <- sequenceA (replicate 4 (satisfy "hex digit" isHexDigit))
      pure (chr (read ("0x" ++ ds)))
