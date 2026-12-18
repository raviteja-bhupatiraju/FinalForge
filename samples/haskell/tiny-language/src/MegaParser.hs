-- | The same grammar with megaparsec, the library most Haskell programs use.
--
-- Compared with 'HandParser': the primitives (@char@, @space@, @many@, ...) come ready
-- made, 'makeExprParser' replaces our precedence ladder with a table, and error messages
-- say which line and column went wrong and what was expected.
module MegaParser (parseProgram) where

import Control.Monad.Combinators.Expr (Operator (..), makeExprParser)
import Data.Void (Void)
import Lang
import Text.Megaparsec
import Text.Megaparsec.Char
import qualified Text.Megaparsec.Char.Lexer as L

type Parser = Parsec Void String

-- | White space that does not include newlines, plus comments.
blanks :: Parser ()
blanks = L.space hspace1 (L.skipLineComment "#") empty

lexeme :: Parser a -> Parser a
lexeme = L.lexeme blanks

symbol :: String -> Parser String
symbol = L.symbol blanks

identifier :: Parser String
identifier = lexeme ((:) <$> letterChar <*> many (alphaNumChar <|> char '_')) <?> "name"

number :: Parser Double
number = lexeme (try L.float <|> fromIntegral <$> (L.decimal :: Parser Integer)) <?> "number"

atom :: Parser Expr
atom = Num <$> number <|> Var <$> identifier <|> between (symbol "(") (symbol ")") expr

-- | The precedence table: first row binds tightest.
expr :: Parser Expr
expr =
  makeExprParser
    atom
    [ [Prefix (Neg <$ symbol "-")]
    , [InfixR (Bin Pow <$ symbol "^")]
    , [InfixL (Bin Mul <$ symbol "*"), InfixL (Bin Div <$ symbol "/")]
    , [InfixL (Bin Add <$ symbol "+"), InfixL (Bin Sub <$ symbol "-")]
    ]

statement :: Parser Stmt
statement = do
  name <- identifier
  if name == "print"
    then Print <$> expr
    else Assign name <$> (symbol "=" *> expr)

program :: Parser Program
program = separators *> many (statement <* (separators1 <|> eof)) <* eof
  where
    separators = skipMany (oneOf ";\n" *> blanks)
    separators1 = skipSome (oneOf ";\n" *> blanks)

parseProgram :: String -> Either String Program
parseProgram src = either (Left . errorBundlePretty) Right (parse (blanks *> program) "script" src)
