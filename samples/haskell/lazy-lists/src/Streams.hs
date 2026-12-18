-- | Haskell computes a value only when somebody asks for it.  That makes
-- /infinite/ lists ordinary: you describe all of them and take what you need.
module Streams
  ( primes
  , isPrime
  , fibs
  , hamming
  , pascal
  , collatz
  , longestCollatz
  , triangulars
  , lookAndSay
  ) where

-- | The primes, defined with the primes: a number is prime if no earlier prime
-- up to its square root divides it.  The definition refers to itself and works because
-- @2 : ...@ gives the first element before anything else is needed.
primes :: [Int]
primes = 2 : filter isPrime [3, 5 ..]

isPrime :: Int -> Bool
isPrime n
  | n < 2 = False
  | otherwise = all (\p -> n `mod` p /= 0) (takeWhile (\p -> p * p <= n) primes)

-- | Each Fibonacci number is the sum of the two before it:
--
-- > fibs       = 0 : 1 : 1 : 2 : 3 : ...
-- > tail fibs  = 1 : 1 : 2 : 3 : 5 : ...
-- > sum        = 1 : 2 : 3 : 5 : 8 : ...   (this is the tail of the tail of fibs)
fibs :: [Integer]
fibs = 0 : 1 : zipWith (+) fibs (tail fibs)

-- | Numbers whose only prime factors are 2, 3 and 5, in order, without gaps or repeats.
-- (Hamming's problem: famous because it is hard with loops and short with laziness.)
hamming :: [Integer]
hamming = 1 : merge3 (map (* 2) hamming) (map (* 3) hamming) (map (* 5) hamming)
  where
    merge3 a b c = merge a (merge b c)
    merge xs@(x : xt) ys@(y : yt) = case compare x y of
      LT -> x : merge xt ys
      GT -> y : merge xs yt
      EQ -> x : merge xt yt
    merge xs [] = xs
    merge [] ys = ys

-- | Each row is built from the row before; the list of rows never ends.
pascal :: [[Integer]]
pascal = iterate (\row -> zipWith (+) (0 : row) (row ++ [0])) [1]

-- | The sequence of the Collatz problem, from @n@ down to 1 (hopefully: nobody has proved it ends).
collatz :: Int -> [Int]
collatz = takeWhile (/= 1) . iterate step
  where
    step k = if even k then k `div` 2 else 3 * k + 1

-- | The start below @limit@ with the longest sequence, and its length.
longestCollatz :: Int -> (Int, Int)
longestCollatz limit = maximumOn snd [(n, length (collatz n)) | n <- [1 .. limit - 1]]
  where
    maximumOn f = foldr1 (\a b -> if f a >= f b then a else b)

-- | 1, 3, 6, 10, ...: a running total of 1, 2, 3, ...
triangulars :: [Int]
triangulars = scanl1 (+) [1 ..]

-- | "1", "11", "21", "1211", ...: each term describes the one before.
lookAndSay :: [String]
lookAndSay = iterate next "1"
  where
    next s = concat [show (length g) ++ [head g] | g <- groupRuns s]
    groupRuns [] = []
    groupRuns (c : cs) = let (same, rest) = span (== c) cs in (c : same) : groupRuns rest
