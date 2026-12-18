-- | Turning what a customer typed (strings) into a trustworthy 'Order'.
--
-- The small checks are plain functions returning @Either String a@.  Two ways to
-- combine them:
--
--   * 'validateFirst': do-notation, stops at the first problem;
--   * 'validateAll':   applicative style, reports every problem.
module Order
  ( Raw (..)
  , Line (..)
  , Order (..)
  , catalog
  , price
  , quantity
  , validateFirst
  , validateAll
  , total
  , money
  ) where

import Control.Monad (when)
import Validation

-- | What arrives from the web form: all text.
data Raw = Raw
  { rawName :: String
  , rawEmail :: String
  , rawLines :: [(String, String)] -- ^ (product code, quantity text)
  }
  deriving (Show)

data Line = Line {sku :: String, qty :: Int, unitCents :: Int}
  deriving (Show, Eq)

data Order = Order {customerName :: String, customerEmail :: String, orderLines :: [Line]}
  deriving (Show, Eq)

-- | Harbor Foods price list, in cents.
catalog :: [(String, Int)]
catalog = [("TROUT", 1850), ("SHRIMP", 2400), ("RYE", 650), ("CHOWDER", 900)]

-- | A lookup that may find nothing: 'Maybe'.
price :: String -> Maybe Int
price code = lookup code catalog

nonEmpty :: String -> String -> Either String String
nonEmpty what s
  | all (== ' ') s = Left (what ++ " is empty")
  | otherwise = Right s

email :: String -> Either String String
email e = case break (== '@') e of
  (_ : _, '@' : domain) | '.' `elem` domain -> Right e
  _ -> Left ("not an e-mail address: " ++ show e)

quantity :: String -> Either String Int
quantity t = case reads t of
  [(n, "")]
    | n >= 1 && n <= 1000 -> Right n
    | otherwise -> Left ("quantity out of range: " ++ show (n :: Int))
  _ -> Left ("quantity is not a number: " ++ show t)

-- | One order line.  The product is a 'Maybe' that we turn into an 'Either' with a message.
line :: (String, String) -> Either String Line
line (code, q) = either (Left . ((code ++ ": ") ++)) Right $ do
  p <- maybe (Left "unknown product") Right (price code)
  n <- quantity q
  pure (Line code n p)

atLeastOne :: [a] -> Either String ()
atLeastOne xs = when (null xs) (Left "an order needs at least one line")

-- | Do-notation: each @<-@ continues only if the step before succeeded.
validateFirst :: Raw -> Either String Order
validateFirst r = do
  n <- nonEmpty "name" (rawName r)
  e <- email (rawEmail r)
  ls <- mapM line (rawLines r)
  atLeastOne ls
  pure (Order n e ls)

-- | Applicative style: the same checks, but independent.  @<$>@ and @<*>@ glue the
-- results into an 'Order' when all succeed, and the errors are appended when not.
validateAll :: Raw -> Either [String] Order
validateAll r =
  toEither $
    Order
      <$> check (nonEmpty "name" (rawName r))
      <*> check (email (rawEmail r))
      <*> (traverse (check . line) (rawLines r) <* check (atLeastOne (rawLines r)))
  where
    check = fromEither

total :: Order -> Int
total o = sum [qty l * unitCents l | l <- orderLines o]

-- | 1850 -> "$18.50"
money :: Int -> String
money c = "$" ++ show (c `div` 100) ++ "." ++ pad (c `mod` 100)
  where
    pad n = if n < 10 then '0' : show n else show n
