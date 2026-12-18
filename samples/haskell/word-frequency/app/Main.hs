module Main (main) where

import Corpus
import qualified Data.Map.Strict as Map
import Data.Ord (Down (..), comparing)
import Data.List (sortBy)
import qualified Data.Set as Set
import System.Environment (getArgs)
import Words

main :: IO ()
main = do
  args <- getArgs
  -- With file names on the command line we read them; without, the bundled notes.
  text <- if null args then pure sampleText else concat <$> mapM readFile args
  let ws = tokenize text
      freq = frequencies ws
      content = Map.filterWithKey (\w _ -> not (w `Set.member` stopWords)) freq
  putStrLn (show (length ws) ++ " words, " ++ show (Map.size freq) ++ " different ones")

  putStrLn "\nMost common words:"
  mapM_ (putStrLn . ("  " ++)) (histogram 30 (topN 8 freq))

  putStrLn "\nMost common words without the filler:"
  mapM_ (putStrLn . ("  " ++)) (histogram 30 (topN 8 content))

  putStrLn "\nMost common word pairs:"
  let pairs = sortBy (comparing (Down . snd) <> comparing fst) (Map.toList (bigrams ws))
  mapM_ (\((a, b), n) -> putStrLn ("  " ++ a ++ " " ++ b ++ ": " ++ show n)) (take 5 pairs)

  putStrLn "\nAnagram families (same letters, different words):"
  mapM_ (putStrLn . ("  " ++) . unwords) (anagramFamilies (Map.keys freq))

  putStrLn ("\nLongest words: " ++ unwords (longestWords 5 ws))
