module Main (main) where

import Control.Concurrent (getNumCapabilities, threadDelay)
import Control.Concurrent.Async (concurrently, race)
import Control.DeepSeq (NFData, force)
import Control.Exception (evaluate)
import Data.Time.Clock (diffUTCTime, getCurrentTime)
import Work

-- | Time a pure value (forced) and return it with the seconds it took.
timed :: NFData a => String -> a -> IO a
timed label x = do
  t0 <- getCurrentTime
  r <- evaluate (force x)
  t1 <- getCurrentTime
  putStrLn ("   " ++ label ++ ": " ++ show (realToFrac (diffUTCTime t1 t0) :: Double) ++ " s")
  pure r

main :: IO ()
main = do
  cores <- getNumCapabilities
  putStrLn ("Running with " ++ show cores ++ " cores (+RTS -N<k> chooses; -s shows sparks).")

  putStrLn "\n1. Longest Collatz chain below 1500000"
  s <- timed "sequential" (longestCollatz 1500000)
  p <- timed "parallel  " (longestCollatzPar 1500000)
  putStrLn ("   same answer: " ++ show (s == p) ++ " " ++ show s)

  putStrLn "\n2. parMap: primes in 64 blocks of 20000 numbers"
  a <- timed "sequential" (primesPerBlock 64 20000 1000000)
  b <- timed "parallel  " (primesPerBlockPar 64 20000 1000000)
  putStrLn ("   same answer: " ++ show (a == b) ++ ", " ++ show (sum a) ++ " primes")

  putStrLn "\n3. async: do two I/O jobs at once, or take whichever finishes first"
  (x, y) <- concurrently (threadDelay 200000 >> pure "first report") (threadDelay 300000 >> pure "second report")
  putStrLn ("   concurrently: " ++ x ++ " and " ++ y ++ " (took about 0.3 s, not 0.5 s)")
  winner <- race (threadDelay 500000 >> pure "slow mirror") (threadDelay 50000 >> pure "fast mirror")
  putStrLn ("   race: " ++ either id id winner)

  putStrLn "\n(Parallel speed-up depends on your cores; on one core the timings are about equal.)"
