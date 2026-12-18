-- | Both monads at work on Harbor Foods paperwork.
module Invoice
  ( Config (..)
  , defaultConfig
  , invoice
  , holidayInvoice
  , gcdLog
  , collatzSteps
  , countingSum
  ) where

import Data.Monoid (Sum (..))
import Reader
import Writer

-- | Settings every price calculation needs.  Prices are whole cents.
data Config = Config
  { taxPercent :: Int
  , discountPercent :: Int
  , symbol :: String
  }
  deriving (Show)

defaultConfig :: Config
defaultConfig = Config {taxPercent = 8, discountPercent = 0, symbol = "$"}

-- Each function below says "I need a Config" in its TYPE, not in an extra argument.

discounted :: Int -> Reader Config Int
discounted cents = do
  d <- asks discountPercent
  pure (cents - cents * d `div` 100)

withTax :: Int -> Reader Config Int
withTax cents = do
  t <- asks taxPercent
  pure (cents + cents * t `div` 100)

money :: Int -> Reader Config String
money cents = do
  s <- asks symbol
  pure (s ++ show (cents `div` 100) ++ "." ++ pad (cents `mod` 100))
  where
    pad n = if n < 10 then '0' : show n else show n

-- | One line of the invoice: discount, then tax, then format.
line :: (String, Int) -> Reader Config String
line (item, cents) = do
  final <- discounted cents >>= withTax
  shown <- money final
  pure (item ++ ": " ++ shown)

-- | The whole invoice, plus a total.
invoice :: [(String, Int)] -> Reader Config [String]
invoice items = do
  ls <- mapM line items
  finals <- mapM (\(_, c) -> discounted c >>= withTax) items
  t <- money (sum finals)
  pure (ls ++ ["TOTAL: " ++ t])

-- | The same invoice with a 20% discount, without touching the caller's Config.
holidayInvoice :: [(String, Int)] -> Reader Config [String]
holidayInvoice = local (\c -> c {discountPercent = 20}) . invoice

-- | Euclid's algorithm that explains itself.
gcdLog :: Int -> Int -> Writer [String] Int
gcdLog a 0 = do
  tell [show a ++ " is the answer"]
  pure a
gcdLog a b = do
  tell [show a ++ " mod " ++ show b ++ " = " ++ show (a `mod` b)]
  gcdLog b (a `mod` b)

-- | Collatz steps, where the "log" is a count: @Sum Int@ is a 'Monoid' (plus, starting at 0).
collatzSteps :: Int -> Writer (Sum Int) Int
collatzSteps 1 = pure 1
collatzSteps n = do
  tell (Sum 1)
  collatzSteps (if even n then n `div` 2 else 3 * n + 1)

-- | Sum a list and count how many additions happened, in the same pass.
countingSum :: [Int] -> Writer (Sum Int) Int
countingSum = go 0
  where
    go acc [] = pure acc
    go acc (x : xs) = tell (Sum 1) >> go (acc + x) xs
