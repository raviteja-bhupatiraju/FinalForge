-- | A JSON value as an algebraic data type, and everything we do with it:
-- print it compactly, print it indented, and look things up inside it.
--
-- The point of the exercise: the type has six constructors, and every function
-- below is just "one equation per constructor".  If you forget a case, GHC's
-- -Wall tells you (try deleting the JNull line of 'render').
module Json
  ( Json (..)
  , render
  , pretty
  , depth
  , Step (..)
  , query
  , keys
  ) where

import Data.Char (isControl, ord)
import Data.List (intercalate)
import Numeric (showHex)

-- | Every JSON document is exactly one of these.
data Json
  = JNull
  | JBool Bool
  | JNumber Double
  | JString String
  | JArray [Json]
  | JObject [(String, Json)] -- ^ a list, not a Map, so key order is kept
  deriving (Show, Eq)

-- | Compact text: no spaces, one line.
render :: Json -> String
render JNull = "null"
render (JBool b) = if b then "true" else "false"
render (JNumber n) = renderNumber n
render (JString s) = quote s
render (JArray xs) = "[" ++ intercalate "," (map render xs) ++ "]"
render (JObject kvs) = "{" ++ intercalate "," [quote k ++ ":" ++ render v | (k, v) <- kvs] ++ "}"

-- | Whole numbers print without the ".0" that 'show' would add.
renderNumber :: Double -> String
renderNumber n
  | n == fromIntegral r = show r
  | otherwise = show n
  where
    r = round n :: Integer

-- | Wrap in quotes and escape what JSON requires.
quote :: String -> String
quote s = "\"" ++ concatMap esc s ++ "\""
  where
    esc '"' = "\\\""
    esc '\\' = "\\\\"
    esc '\n' = "\\n"
    esc '\t' = "\\t"
    esc c
      | isControl c = "\\u" ++ replicate (4 - length h) '0' ++ h
      | otherwise = [c]
      where
        h = showHex (ord c) ""

-- | Indented text.  Small arrays of scalars stay on one line so the output
-- reads like something a person would write.
pretty :: Json -> String
pretty = go 0
  where
    go _ v@(JArray xs) | all scalar xs = render' v
    go _ (JArray []) = "[]"
    go _ (JObject []) = "{}"
    go n (JArray xs) =
      "[\n" ++ intercalate ",\n" [pad (n + 1) ++ go (n + 1) x | x <- xs] ++ "\n" ++ pad n ++ "]"
    go n (JObject kvs) =
      "{\n"
        ++ intercalate ",\n" [pad (n + 1) ++ quote k ++ ": " ++ go (n + 1) v | (k, v) <- kvs]
        ++ "\n"
        ++ pad n
        ++ "}"
    go _ v = render v
    pad n = replicate (2 * n) ' '
    scalar (JArray _) = False
    scalar (JObject _) = False
    scalar _ = True
    -- scalars separated by ", " instead of ","
    render' (JArray xs) = "[" ++ intercalate ", " (map render xs) ++ "]"
    render' v = render v

-- | How deeply the document nests.  A number is depth 0, @[1]@ is depth 1.
depth :: Json -> Int
depth (JArray xs) = 1 + maximum (0 : map depth xs)
depth (JObject kvs) = 1 + maximum (0 : map (depth . snd) kvs)
depth _ = 0

-- | One step of a path into a document.
data Step = Key String | Index Int
  deriving (Show, Eq)

-- | Follow a path.  Any wrong turn gives 'Nothing', and 'Maybe''s monad
-- (the @>>=@ in 'foldl') stops at the first one: no null checks anywhere.
--
-- >>> query [Key "orders", Index 0, Key "customer"] doc
query :: [Step] -> Json -> Maybe Json
query path doc = foldl (\acc s -> acc >>= step s) (Just doc) path
  where
    step (Key k) (JObject kvs) = lookup k kvs
    step (Index i) (JArray xs)
      | i >= 0 && i < length xs = Just (xs !! i)
    step _ _ = Nothing

-- | All keys of an object, in order; empty for anything else.
keys :: Json -> [String]
keys (JObject kvs) = map fst kvs
keys _ = []
