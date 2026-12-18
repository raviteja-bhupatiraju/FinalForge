-- | Text to 'Expr', with a hand-written tokenizer and recursive descent.
--
-- Precedence, loosest to tightest:   @\x -> ..@, @let@, @if@   <   @==@   <   @+ -@   <   @*@   <   application.
-- Operators are ordinary functions in the starting environment (see "Infer"), so @a + b@ is read as @(+) a b@.
module Parser (parseExpr) where

import Data.Char (isAlpha, isAlphaNum, isDigit, isSpace)
import Syntax

data Token = TNum Int | TId String | TSym String | TKw String
  deriving (Eq, Show)

keywords :: [String]
keywords = ["let", "in", "if", "then", "else", "true", "false"]

tokenize :: String -> Either String [Token]
tokenize [] = Right []
tokenize (c : cs)
  | isSpace c = tokenize cs
  | isDigit c = let (ds, rest) = span isDigit (c : cs) in (TNum (read ds) :) <$> tokenize rest
  | isAlpha c = let (w, rest) = span (\x -> isAlphaNum x || x == '_' || x == '\'') (c : cs) in ((if w `elem` keywords then TKw w else TId w) :) <$> tokenize rest
  | c == '-', ('>' : rest) <- cs = (TSym "->" :) <$> tokenize rest
  | c == '=', ('=' : rest) <- cs = (TSym "==" :) <$> tokenize rest
  | c `elem` "\\()=+-*" = (TSym [c] :) <$> tokenize cs
  | otherwise = Left ("unexpected character " ++ show c)

-- | A parser takes the tokens and returns a result and the tokens left.
type P a = [Token] -> Either String (a, [Token])

expect :: Token -> [Token] -> Either String [Token]
expect t (x : xs) | x == t = Right xs
expect t (x : _) = Left ("expected " ++ show' t ++ " but found " ++ show' x)
expect t [] = Left ("expected " ++ show' t ++ " but the input ended")

show' :: Token -> String
show' (TNum n) = show n
show' (TId x) = x
show' (TSym s) = s
show' (TKw k) = k

names :: [Token] -> ([String], [Token])
names ts = ([x | TId x <- ns], rest)
  where
    (ns, rest) = span isId ts
    isId (TId _) = True
    isId _ = False

expr :: P Expr
expr (TSym "\\" : ts) = case names ts of
  ([], _) -> Left "a function needs at least one parameter"
  (ps, ts1) -> do
    ts2 <- expect (TSym "->") ts1
    (body, ts3) <- expr ts2
    Right (foldr ELam body ps, ts3)
expr (TKw "let" : ts) = case names ts of
  ([], _) -> Left "let needs a name"
  (name : params, ts1) -> do
    ts2 <- expect (TSym "=") ts1
    (rhs, ts3) <- expr ts2
    ts4 <- expect (TKw "in") ts3
    (body, ts5) <- expr ts4
    Right (ELet name (foldr ELam rhs params) body, ts5)
expr (TKw "if" : ts) = do
  (c, ts1) <- expr ts
  ts2 <- expect (TKw "then") ts1
  (t, ts3) <- expr ts2
  ts4 <- expect (TKw "else") ts3
  (e, ts5) <- expr ts4
  Right (EIf c t e, ts5)
expr ts = binary add ["=="] ts

add, mul, app :: P Expr
add = binary mul ["+", "-"]
mul = binary app ["*"]

-- | One level of left-associative infix operators.
binary :: P Expr -> [String] -> P Expr
binary next ops ts0 = next ts0 >>= uncurry loop
  where
    loop l (TSym o : rest)
      | o `elem` ops = do
          (r, rest') <- next rest
          loop (EApp (EApp (EVar o) l) r) rest'
    loop l rest = Right (l, rest)

-- | Application: one or more atoms side by side.
app ts0 = atom ts0 >>= uncurry loop
  where
    loop f ts
      | startsAtom ts = do
          (x, rest) <- atom ts
          loop (EApp f x) rest
      | otherwise = Right (f, ts)
    startsAtom (TNum _ : _) = True
    startsAtom (TId _ : _) = True
    startsAtom (TKw "true" : _) = True
    startsAtom (TKw "false" : _) = True
    startsAtom (TSym "(" : _) = True
    startsAtom _ = False

atom :: P Expr
atom (TNum n : ts) = Right (EInt n, ts)
atom (TKw "true" : ts) = Right (EBool True, ts)
atom (TKw "false" : ts) = Right (EBool False, ts)
atom (TId x : ts) = Right (EVar x, ts)
atom (TSym "(" : ts) = do
  (e, ts1) <- expr ts
  ts2 <- expect (TSym ")") ts1
  Right (e, ts2)
atom (t : _) = Left ("unexpected " ++ show' t)
atom [] = Left "the input ended too early"

parseExpr :: String -> Either String Expr
parseExpr src = do
  toks <- tokenize src
  (e, rest) <- expr toks
  case rest of
    [] -> Right e
    (t : _) -> Left ("unexpected " ++ show' t)
