{-# LANGUAGE RankNTypes #-}

module Main (main) where

import Control.Monad (unless)
import qualified Data.Map as Map
import Lens
import Model
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

-- The three lens laws, tried on given samples.
lawGetSet, lawSetGet, lawSetSet :: (Eq s, Eq a) => Lens s a -> [s] -> [a] -> Bool
lawGetSet l ss _ = and [set l (view l s) s == s | s <- ss] -- put back what you read: no change
lawSetGet l ss as = and [view l (set l a s) == a | s <- ss, a <- as] -- read what you wrote
lawSetSet l ss as = and [set l b (set l a s) == set l b s | s <- ss, a <- as, b <- as] -- the last write wins

main :: IO ()
main = do
  putStrLn "Lenses"
  let c = harborFoods
      people = c ^.. depots . traversed . manager
      ds = c ^. depots
  results <-
    sequence
      [ check "view" (c ^. companyName == "Harbor Foods")
      , check "set" ((c & companyName .~ "X") ^. companyName == "X")
      , check "set leaves everything else alone" ((c & companyName .~ "X") ^. depots == ds)
      , check "composed view" (c ^.. depots . traversed . city == ["Bayside", "Northpier", "Southquay"])
      , check "deep over" ((c & depots . traversed . manager . age %~ (+ 1)) ^.. depots . traversed . manager . age == [42, 36, 53])
      , check "sumOf over nested maps" (sumOf (depots . traversed . stock . traversed) c == 40 + 120 + 15 + 60 + 8)
      , check "ix touches only existing keys" ((c & depots . traversed . stock . ix "trout" .~ 0) ^.. depots . traversed . stock . ix "trout" == [0, 0])
      , check "at inserts and deletes" (let m = Map.fromList [(1 :: Int, 'a')] in (m & at 2 .~ Just 'b') Map.! 2 == 'b' && Map.null (m & at 1 .~ Nothing))
      , check "lens law: get-set (name)" (lawGetSet name people ["x", "y"])
      , check "lens law: set-get (name)" (lawSetGet name people ["x", "y"])
      , check "lens law: set-set (age)" (lawSetSet age people [1, 2, 3])
      , check "lens law: get-set (composed)" (lawGetSet (manager . name) ds ["z"])
      , check "lens law: set-get (composed)" (lawSetGet (manager . age) ds [9, 10])
      , check "both" ((((1, 2) :: (Int, Int)) & both %~ (+ 1)) == (2, 3))
      , check "preview of nothing" (preview (traversed . city) ([] :: [Depot]) == Nothing)
      , check "prism matches" (((Just 1 :: Maybe Int) & prismT _Just' %~ (+ 1)) == Just 2)
      , check "prism skips" (((Right 'x' :: Either Int Char) & prismT _Left' %~ (+ 1)) == Right 'x')
      , check "build" (build _Just' 'a' == Just 'a')
      ]
  unless (and results) exitFailure
