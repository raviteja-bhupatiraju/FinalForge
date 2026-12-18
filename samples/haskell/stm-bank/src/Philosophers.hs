-- | Five philosophers sit at a round table with one fork between each pair.  To eat, a
-- philosopher needs both neighbouring forks.  With locks, everyone grabbing the left fork
-- first deadlocks the table.  With STM, taking BOTH forks is one transaction: either you get
-- both or you wait, so deadlock cannot happen.
module Philosophers (dine) where

import Control.Concurrent (threadDelay)
import Control.Concurrent.Async (mapConcurrently)
import Control.Concurrent.STM
import Control.Monad (forM_, replicateM)

type Fork = TMVar ()

-- | @dine n meals@ seats @n@ philosophers who each eat @meals@ times; returns how many meals
-- each one ate (it always equals @meals@, or the program would hang: that is the test).
dine :: Int -> Int -> IO [Int]
dine n meals = do
  forks <- replicateM n (newTMVarIO ()) :: IO [Fork]
  eaten <- replicateM n (newTVarIO 0)
  let philosopher i = do
        let left = forks !! i
            right = forks !! ((i + 1) `mod` n)
        forM_ [1 .. meals] $ \_ -> do
          atomically (takeTMVar left >> takeTMVar right) -- both or none
          threadDelay 200 -- eating
          atomically (modifyTVar' (eaten !! i) (+ 1) >> putTMVar left () >> putTMVar right ())
          threadDelay 100 -- thinking
  _ <- mapConcurrently philosopher [0 .. n - 1]
  mapM readTVarIO eaten
