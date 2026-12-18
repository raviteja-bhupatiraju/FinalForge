-- | Text statistics as a pipeline: split the text, clean it, count it, rank it.
-- Every step is a small pure function; @.@ glues them, reading right to left.
module Words
  ( tokenize
  , frequencies
  , topN
  , bigrams
  , anagramFamilies
  , histogram
  , longestWords
  , stopWords
  ) where

import Data.Char (isAlpha, toLower)
import Data.List (foldl', sort, sortBy)
import qualified Data.Map.Strict as Map
import Data.Ord (Down (..), comparing)
import qualified Data.Set as Set

-- | Lower-case words made of letters (and inner apostrophes): "Don't PANIC!" -> ["don't", "panic"].
tokenize :: String -> [String]
tokenize = filter (not . null) . map trim . words . map clean
  where
    clean c = if isAlpha c || c == '\'' then toLower c else ' '
    trim = dropWhile (== '\'') . reverse . dropWhile (== '\'') . reverse

-- | How often each word occurs.  @insertWith (+)@ adds one to the count, starting from 1.
-- (The strict fold and strict Map avoid building a big pile of unevaluated additions.)
frequencies :: [String] -> Map.Map String Int
frequencies = foldl' (\m w -> Map.insertWith (+) w 1 m) Map.empty

-- | The @n@ most common entries: biggest count first, alphabetical among equal counts.
topN :: Int -> Map.Map String Int -> [(String, Int)]
topN n = take n . sortBy (comparing (Down . snd) <> comparing fst) . Map.toList

-- | Neighbouring word pairs, counted.
bigrams :: [String] -> Map.Map (String, String) Int
bigrams ws = foldl' (\m p -> Map.insertWith (+) p 1 m) Map.empty (zip ws (drop 1 ws))

-- | Words that are rearrangements of each other: "listen" and "silent" share the key "eilnst".
-- The key IS the sorted letters; @fromListWith@ collects the words under it.
anagramFamilies :: [String] -> [[String]]
anagramFamilies ws =
  [ Set.toList family
  | family <- Map.elems (Map.fromListWith Set.union [(sort w, Set.singleton w) | w <- ws, length w > 2])
  , Set.size family > 1
  ]

-- | Horizontal bars, scaled so the largest fills @width@ characters.
histogram :: Int -> [(String, Int)] -> [String]
histogram _ [] = []
histogram width rows = [pad label ++ " " ++ replicate (bar n) '#' ++ " " ++ show n | (label, n) <- rows]
  where
    biggest = maximum (map snd rows)
    labelWidth = maximum (map (length . fst) rows)
    pad s = s ++ replicate (labelWidth - length s) ' '
    bar n = max 1 (n * width `div` biggest)

-- | The longest distinct words.
longestWords :: Int -> [String] -> [String]
longestWords n = take n . sortBy (comparing (Down . length) <> comparing id) . Set.toList . Set.fromList

-- | Very common words that say little.
stopWords :: Set.Set String
stopWords = Set.fromList (words "the a an and or of to in on at is are was were it its for with by from as that this be we our you your i they them their there then than so not but if into out up")
