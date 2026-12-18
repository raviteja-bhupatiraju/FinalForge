module Main (main) where

import Bank
import Control.Concurrent (forkIO, threadDelay)
import Control.Concurrent.Async (mapConcurrently_)
import Control.Concurrent.STM
import Philosophers

-- | A tiny deterministic random number generator, so every run does the same transfers.
next :: Int -> Int
next s = (s * 1103515245 + 12345) `mod` 2147483648

-- | One worker thread: @count@ random transfers between random accounts.
worker :: [Account] -> Int -> Int -> IO ()
worker accs seed count = go seed count
  where
    n = length accs
    go _ 0 = pure ()
    go s k = do
      let s1 = next s
          s2 = next s1
          s3 = next s2
          from = accs !! (s1 `div` 7 `mod` n)
          to = accs !! (s2 `div` 7 `mod` n)
          amount = 1 + s3 `div` 7 `mod` 300
      _ <- atomically (tryTransfer from to amount)
      go s3 (k - 1)

main :: IO ()
main = do
  putStrLn "1. Eight threads, 2000 transfers each, five accounts:"
  accs <- mapM newAccount (replicate 5 1000)
  before <- atomically (total accs)
  mapConcurrently_ (\w -> worker accs (w * 7919) 2000) [1 .. 8]
  after <- atomically (total accs)
  balances <- atomically (mapM balance accs)
  putStrLn ("   balances: " ++ show balances)
  putStrLn ("   total before " ++ show before ++ ", after " ++ show after ++ (if before == after then ": nothing lost or created" else ": BUG"))

  putStrLn "\n2. retry: a transfer of 500 from an empty account waits for funds"
  a <- newAccount 0
  b <- newAccount 0
  done <- newEmptyTMVarIO
  _ <- forkIO (atomically (transfer a b 500) >> atomically (putTMVar done ()))
  threadDelay 20000
  waiting <- atomically (isEmptyTMVar done)
  putStrLn ("   after 20 ms the transfer is still waiting: " ++ show waiting)
  atomically (deposit a 700)
  atomically (takeTMVar done)
  ra <- atomically (balance a)
  rb <- atomically (balance b)
  putStrLn ("   after a deposit of 700 it went through: a=" ++ show ra ++ " b=" ++ show rb)

  putStrLn "\n3. orElse: try without waiting"
  r1 <- atomically (transferEither a b 5000)
  r2 <- atomically (transferEither a b 50)
  putStrLn ("   5000 -> " ++ show r1 ++ "; 50 -> " ++ show r2)

  putStrLn "\n4. Five dining philosophers, 30 meals each:"
  meals <- dine 5 30
  putStrLn ("   meals eaten: " ++ show meals ++ " (nobody starved, no deadlock)")
