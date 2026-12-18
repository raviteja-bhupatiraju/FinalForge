{-# LANGUAGE BangPatterns #-}

-- | The library's logic: plain Haskell, no foreign types, tested by tests/Spec.hs.
-- "Exports" turns these into C functions.
module Logic
  ( add
  , fib
  , adler32
  , wordCount
  , Stats (..)
  , summarize
  , Counter
  , newCounter
  , nextCounter
  , greeting
  ) where

import Data.Bits (shiftL, (.|.))
import qualified Data.ByteString as B
import Data.IORef (IORef, atomicModifyIORef', newIORef)
import Data.Int (Int64)
import Data.List (foldl')
import Data.Word (Word32, Word64)

-- | @a + b@, wrapping around on overflow.
add :: Int64 -> Int64 -> Int64
add = (+)

-- | The n-th Fibonacci number modulo 2^64.
fib :: Word32 -> Word64
fib n = go n 0 1
  where
    go :: Word32 -> Word64 -> Word64 -> Word64
    go 0 !a _ = a
    go k !a !b = go (k - 1) b (a + b)

-- | The Adler-32 checksum of the bytes (the one zlib uses).
adler32 :: B.ByteString -> Word32
adler32 bytes = b `shiftL` 16 .|. a
  where
    (a, b) = B.foldl' step (1, 0) bytes
    step (!x, !y) byte =
      let x' = (x + fromIntegral byte) `mod` 65521
       in (x', (y + x') `mod` 65521)

-- | The runs of bytes that are not ASCII whitespace.
wordCount :: B.ByteString -> Int
wordCount = snd . B.foldl' step (False, 0)
  where
    step (!inWord, !n) byte
      | isSpace byte = (False, n)
      | inWord = (True, n)
      | otherwise = (True, n + 1)
    isSpace byte = byte == 32 || (byte >= 9 && byte <= 13)

-- | Minimum, maximum and mean.
data Stats = Stats {statMin :: !Double, statMax :: !Double, statMean :: !Double}
  deriving (Eq, Show)

-- | The 'Stats' of the values, or 'Nothing' for none.
summarize :: [Double] -> Maybe Stats
summarize [] = Nothing
summarize xs@(x : rest) =
  Just (Stats (foldl' min x rest) (foldl' max x rest) (sum xs / fromIntegral (length xs)))

-- | Hands out consecutive numbers; safe for concurrent use.
newtype Counter = Counter (IORef Int64)

-- | A counter whose first 'nextCounter' is @start@.
newCounter :: Int64 -> IO Counter
newCounter start = Counter <$> newIORef start

-- | The current value; advances the counter.
nextCounter :: Counter -> IO Int64
nextCounter (Counter ref) = atomicModifyIORef' ref (\n -> (n + 1, n))

-- | @"Hello, <name>!"@.
greeting :: String -> String
greeting name = "Hello, " ++ name ++ "!"
