-- | Bank accounts shared by many threads, with no locks anywhere.
--
-- Software transactional memory (STM) works like database transactions for memory: an
-- 'STM' action reads and writes 'TVar's, and 'atomically' runs it all-or-nothing, as if
-- no other thread existed.  If another thread changed what we read, the transaction
-- silently runs again.  So there are no deadlocks to avoid and no half-done transfers.
module Bank
  ( Account
  , newAccount
  , balance
  , deposit
  , transfer
  , tryTransfer
  , transferEither
  , total
  ) where

import Control.Concurrent.STM
import Control.Monad (when)

type Account = TVar Int

newAccount :: Int -> IO Account
newAccount = newTVarIO

balance :: Account -> STM Int
balance = readTVar

deposit :: Account -> Int -> STM ()
deposit acc n = modifyTVar' acc (+ n)

-- | Move money.  When the account is short, 'retry' says "this transaction cannot
-- continue yet": the thread sleeps until one of the TVars it read changes, and then
-- tries again from the start.  Blocking costs nothing and needs no condition variable.
transfer :: Account -> Account -> Int -> STM ()
transfer from to n = do
  b <- readTVar from
  when (b < n) retry
  modifyTVar' from (subtract n)
  modifyTVar' to (+ n)

-- | 'orElse' tries the left side and, if it would block, the right side: here "give up".
-- Transactions compose; locks do not.
tryTransfer :: Account -> Account -> Int -> STM Bool
tryTransfer from to n = (transfer from to n >> pure True) `orElse` pure False

-- | The same with a reason, and a check that never lets a bug create money.
transferEither :: Account -> Account -> Int -> STM (Either String ())
transferEither from to n
  | n <= 0 = pure (Left "amount must be positive")
  | otherwise = do
      ok <- tryTransfer from to n
      pure (if ok then Right () else Left "insufficient funds")

-- | The sum of all balances, read as ONE consistent snapshot.  Reading the accounts one by
-- one while others move money could give any total; inside one transaction it cannot.
total :: [Account] -> STM Int
total accs = sum <$> mapM readTVar accs
