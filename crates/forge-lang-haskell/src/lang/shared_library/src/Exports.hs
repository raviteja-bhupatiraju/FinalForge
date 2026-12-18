{-# LANGUAGE ForeignFunctionInterface #-}

-- | The C ABI: every @foreign export ccall@ here is a C symbol of the shared library.
-- This module only converts between C and Haskell types; the logic is in "Logic".
--
-- Rules that keep it safe:
--
--   * C memory passed in is only read during the call (the byte views copy nothing,
--     so they must not outlive it); Haskell memory never leaves the library.
--   * Strings and counters returned to C are released by the matching @_free@ function.
--   * Strings are converted with 'utf8', not the locale encoding.
--   * The GHC runtime must be running: see cbits/runtime.c ($ID_init / $ID_shutdown).
module Exports () where

import qualified Data.ByteString as B
import qualified Data.ByteString.Unsafe as BU
import Data.Int (Int64)
import Data.Word (Word32, Word64, Word8)
import Foreign.C.String (CString)
import Foreign.C.Types (CChar, CDouble (..), CInt (..), CSize (..))
import Foreign.Marshal.Alloc (free)
import Foreign.Marshal.Array (peekArray)
import Foreign.Ptr (Ptr, castPtr, nullPtr)
import Foreign.StablePtr (StablePtr, castStablePtrToPtr, deRefStablePtr, freeStablePtr, newStablePtr)
import Foreign.Storable (pokeByteOff)
import qualified GHC.Foreign as Foreign
import GHC.IO.Encoding (utf8)
import Logic

foreign export ccall "$ID_version" c_version :: Word32
foreign export ccall "$ID_add" c_add :: Int64 -> Int64 -> Int64
foreign export ccall "$ID_fib" c_fib :: Word32 -> Word64
foreign export ccall "$ID_checksum" c_checksum :: Ptr Word8 -> CSize -> IO Word32
foreign export ccall "$ID_word_count" c_word_count :: Ptr CChar -> CSize -> IO CSize
foreign export ccall "$ID_stats" c_stats :: Ptr CDouble -> CSize -> Ptr CDouble -> IO CInt
foreign export ccall "$ID_counter_new" c_counter_new :: Int64 -> IO (StablePtr Counter)
foreign export ccall "$ID_counter_next" c_counter_next :: StablePtr Counter -> IO Int64
foreign export ccall "$ID_counter_free" c_counter_free :: StablePtr Counter -> IO ()
foreign export ccall "$ID_greet" c_greet :: CString -> IO CString
foreign export ccall "$ID_string_free" c_string_free :: CString -> IO ()

c_version :: Word32
c_version = 1

c_add :: Int64 -> Int64 -> Int64
c_add = add

c_fib :: Word32 -> Word64
c_fib = fib

-- | The @n@ bytes at @p@ without copying; empty for a null pointer or length 0.
bytesAt :: Ptr a -> CSize -> IO B.ByteString
bytesAt p n
  | p == nullPtr || n == 0 = pure B.empty
  | otherwise = BU.unsafePackCStringLen (castPtr p, fromIntegral n)

c_checksum :: Ptr Word8 -> CSize -> IO Word32
c_checksum p n = adler32 <$> bytesAt p n

c_word_count :: Ptr CChar -> CSize -> IO CSize
c_word_count p n = fromIntegral . wordCount <$> bytesAt p n

-- | @out@ is a @struct { double min, max, mean; }@.
c_stats :: Ptr CDouble -> CSize -> Ptr CDouble -> IO CInt
c_stats values count out
  | values == nullPtr || out == nullPtr = pure 2
  | otherwise = do
      xs <- peekArray (fromIntegral count) values
      case summarize (map (\(CDouble d) -> d) xs) of
        Nothing -> pure 1
        Just (Stats lo hi mean) -> do
          pokeByteOff out 0 (CDouble lo)
          pokeByteOff out 8 (CDouble hi)
          pokeByteOff out 16 (CDouble mean)
          pure 0

-- | A counter handle is a 'StablePtr': a pointer-sized token the garbage collector
-- keeps the counter alive for, until 'c_counter_free'.
c_counter_new :: Int64 -> IO (StablePtr Counter)
c_counter_new start = newCounter start >>= newStablePtr

isNull :: StablePtr a -> Bool
isNull = (== nullPtr) . castStablePtrToPtr

c_counter_next :: StablePtr Counter -> IO Int64
c_counter_next h
  | isNull h = pure 0
  | otherwise = deRefStablePtr h >>= nextCounter

c_counter_free :: StablePtr Counter -> IO ()
c_counter_free h = if isNull h then pure () else freeStablePtr h

-- | The result is malloc'ed by 'Foreign.newCString'; 'c_string_free' frees it.
c_greet :: CString -> IO CString
c_greet name = do
  who <- if name == nullPtr then pure "world" else Foreign.peekCString utf8 name
  Foreign.newCString utf8 (greeting who)

c_string_free :: CString -> IO ()
c_string_free = free
