{-# LANGUAGE DeriveFunctor #-}

-- | A shopping language, as data, and three interpreters for it.
--
-- The program 'basket' below says WHAT to do ("look up a price, charge the card, tell the
-- customer").  It cannot do anything by itself.  An interpreter decides what the words mean:
-- real I/O, a pure simulation for tests, or just counting.  That separation is the entire point.
module Shop
  ( ShopF (..)
  , Shop
  , lookupPrice
  , say
  , charge
  , buy
  , basket
  , catalog
  , runPure
  , runIO
  , instructions
  ) where

import Data.IORef
import Free

-- | The instructions.  The last field of each is "what happens next" (a continuation); for
-- instructions that return something it is a function from that answer.
data ShopF next
  = LookupPrice String (Maybe Int -> next)
  | Say String next
  | Charge Int (Bool -> next)
  deriving (Functor)

type Shop = Free ShopF

lookupPrice :: String -> Shop (Maybe Int)
lookupPrice item = liftF (LookupPrice item id)

say :: String -> Shop ()
say msg = liftF (Say msg ())

-- | Ask the bank to take this many cents; answers whether it worked.
charge :: Int -> Shop Bool
charge cents = liftF (Charge cents id)

-- | Buy @n@ of an item; the cost if it worked.
buy :: String -> Int -> Shop (Maybe Int)
buy item n = do
  found <- lookupPrice item
  case found of
    Nothing -> say ("we do not sell " ++ item) >> pure Nothing
    Just unit -> do
      let cost = n * unit
      ok <- charge cost
      if ok
        then say ("bought " ++ show n ++ " x " ++ item ++ " for " ++ show cost) >> pure (Just cost)
        else say ("payment for " ++ item ++ " was declined") >> pure Nothing

-- | A whole shopping trip; returns how much was spent.
basket :: Shop Int
basket = do
  a <- buy "trout" 2
  b <- buy "caviar" 1
  c <- buy "rye" 3
  d <- buy "shrimp" 1
  let spent = sum [x | Just x <- [a, b, c, d]]
  say ("total spent: " ++ show spent)
  pure spent

-- | Harbor Foods prices in cents.
catalog :: [(String, Int)]
catalog = [("trout", 1850), ("rye", 650), ("shrimp", 2400)]

-- | Interpreter 1: pure.  Takes the prices and a starting balance, returns the result, the
-- messages and the balance left.  Nothing is printed, so a test can compare exact values.
runPure :: [(String, Int)] -> Int -> Shop a -> (a, [String], Int)
runPure prices = go []
  where
    go out balance (Pure a) = (a, reverse out, balance)
    go out balance (Free instr) = case instr of
      LookupPrice item k -> go out balance (k (lookup item prices))
      Say msg k -> go (msg : out) balance k
      Charge cents k
        | cents <= balance -> go out (balance - cents) (k True)
        | otherwise -> go out balance (k False)

-- | Interpreter 2: real input and output, with a balance in an 'IORef'.
runIO :: [(String, Int)] -> Int -> Shop a -> IO a
runIO prices start program = do
  balance <- newIORef start
  foldFree (step balance) program
  where
    step :: IORef Int -> ShopF x -> IO x
    step _ (LookupPrice item k) = pure (k (lookup item prices))
    step _ (Say msg k) = putStrLn ("  shop: " ++ msg) >> pure k
    step ref (Charge cents k) = do
      b <- readIORef ref
      if cents <= b
        then writeIORef ref (b - cents) >> pure (k True)
        else pure (k False)

-- | Interpreter 3: a dry run that answers "yes" to everything and counts instructions.
-- Useful for estimates; it never touches a bank.
instructions :: Shop a -> Int
instructions (Pure _) = 0
instructions (Free instr) = 1 + case instr of
  LookupPrice _ k -> instructions (k (Just 1))
  Say _ k -> instructions k
  Charge _ k -> instructions (k True)
