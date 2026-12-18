{-# LANGUAGE BangPatterns #-}

-- | Pure functions that take a while, and ways to spread them over cores.
--
-- The big idea: because these functions are pure (same input, same output, no side effects),
-- running their pieces in parallel CANNOT change the answer.  There are no data races to
-- reason about.  A 'Strategy' says only HOW to evaluate (sequentially, in parallel, how
-- deeply); the algorithm stays untouched.
module Work
  ( isPrime
  , countPrimesTo
  , collatzLength
  , longestCollatz
  , longestCollatzPar
  , primesPerBlock
  , primesPerBlockPar
  , wordLengthsPar
  ) where

import Control.Parallel.Strategies

-- | Trial division: slow on purpose.
isPrime :: Int -> Bool
isPrime n
  | n < 2 = False
  | otherwise = all (\d -> n `mod` d /= 0) (takeWhile (\d -> d * d <= n) [2 ..])

-- | Primes up to @n@, counted in sequence.
countPrimesTo :: Int -> Int
countPrimesTo n = length (filter isPrime [1 .. n])

-- | Steps of the Collatz sequence from @n@ to 1.
collatzLength :: Int -> Int
collatzLength = go 1
  where
    go !acc 1 = acc
    go !acc n = go (acc + 1) (if even n then n `div` 2 else 3 * n + 1)

-- | The start below @limit@ with the longest Collatz sequence, sequentially.
longestCollatz :: Int -> (Int, Int)
longestCollatz limit = best [(collatzLength n, n) | n <- [1 .. limit - 1]]

-- | The same, with the list evaluated in parallel chunks.  One new line is the only change:
-- @`using` parListChunk 2000 rdeepseq@ means "split the list into chunks of 2000 and evaluate
-- each chunk in its own spark, all the way down".  (With @rseq@ nothing would be gained: it only
-- evaluates a pair to its first constructor, and the slow @collatzLength n@ inside would stay unevaluated.)  Chunks matter: sparking every single element costs more than
-- the work itself.
longestCollatzPar :: Int -> (Int, Int)
longestCollatzPar limit = best ([(collatzLength n, n) | n <- [1 .. limit - 1]] `using` parListChunk 2000 rdeepseq)

best :: [(Int, Int)] -> (Int, Int)
best = maximum

-- | How many primes in each block of numbers @[lo, lo + size)@, one answer per block.
primesPerBlock :: Int -> Int -> Int -> [Int]
primesPerBlock blocks size start = map count [0 .. blocks - 1]
  where
    count b = length (filter isPrime [start + b * size .. start + (b + 1) * size - 1])

-- | @parMap rseq@ is @map@ with every call as a spark: here one spark per block, and a block
-- is plenty of work, so the overhead of sparking is small.  (Sparking each number would not be.)
primesPerBlockPar :: Int -> Int -> Int -> [Int]
primesPerBlockPar blocks size start = parMap rseq count [0 .. blocks - 1]
  where
    count b = length (filter isPrime [start + b * size .. start + (b + 1) * size - 1])

-- | A strategy for nested data: evaluate each word's length fully, in parallel.
wordLengthsPar :: [String] -> [Int]
wordLengthsPar ws = map length ws `using` parList rdeepseq
