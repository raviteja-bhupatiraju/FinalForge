-- | Run-length encoding: "aaabcc" becomes [('a',3),('b',1),('c',2)].
module Rle (encode, decode) where

import Data.List (group)

encode :: String -> [(Char, Int)]
encode = map (\g -> (head g, length g)) . group

decode :: [(Char, Int)] -> String
decode = concatMap (\(c, n) -> replicate n c)
