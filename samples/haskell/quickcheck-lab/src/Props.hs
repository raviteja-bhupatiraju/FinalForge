-- | The properties.  A property is a function that returns a Bool (or a 'Property') and holds
-- /for all/ inputs.  QuickCheck makes up the inputs, runs it 100 times, and when it fails,
-- SHRINKS the input to a smaller one that still fails.
module Props
  ( Op (..)
  , Impl (..)
  , goodQueue
  , badQueue
  , prop_model
  , propertyList
  , genRuns
  ) where

import qualified BadQueue
import qualified Queue
import Rle
import Split
import Test.QuickCheck
import Data.List (sort)

-- | A queue implementation under test, as a record of operations, so the same property runs against both.
data Impl q = Impl
  { iEmpty :: q
  , iPush :: Int -> q -> q
  , iPop :: q -> Maybe (Int, q)
  }

goodQueue :: Impl (Queue.Queue Int)
goodQueue = Impl Queue.empty Queue.push Queue.pop

badQueue :: Impl (BadQueue.Queue Int)
badQueue = Impl BadQueue.empty BadQueue.push BadQueue.pop

-- | What a user can do to a queue.  QuickCheck builds RANDOM SEQUENCES of these.
data Op = Push Int | Pop
  deriving (Show, Eq)

instance Arbitrary Op where
  -- Push twice as often as Pop, or queues would stay too short to reach the bug.
  arbitrary = frequency [(2, Push <$> arbitrary), (1, pure Pop)]
  -- Shrinking: a Push can become a Push of a smaller number; a Pop cannot shrink.
  shrink (Push n) = Push <$> shrink n
  shrink Pop = []

-- | The model: the simplest possible queue is a list.
modelRun :: [Op] -> [Maybe Int]
modelRun = go []
  where
    go _ [] = []
    go q (Push n : ops) = go (q ++ [n]) ops
    go [] (Pop : ops) = Nothing : go [] ops
    go (x : q) (Pop : ops) = Just x : go q ops

-- | The real thing.  Same operations, same answers (what each Pop returned).
implRun :: Impl q -> [Op] -> [Maybe Int]
implRun impl = go (iEmpty impl)
  where
    go _ [] = []
    go q (Push n : ops) = go (iPush impl n q) ops
    go q (Pop : ops) = case iPop impl q of
      Nothing -> Nothing : go q ops
      Just (x, q') -> Just x : go q' ops

-- | THE model test: for every sequence of operations, the implementation behaves like the list.
prop_model :: Impl q -> [Op] -> Bool
prop_model impl ops = implRun impl ops == modelRun ops

-- | A generator for strings that actually contain runs (random strings almost never repeat a
-- letter, so a roundtrip test on them would prove little).
genRuns :: Gen String
genRuns = concat <$> listOf run
  where
    run = do
      c <- elements "abc"
      n <- choose (1, 5)
      pure (replicate n c)

-- | (name, property) pairs, used by the tests and the program.
propertyList :: [(String, Property)]
propertyList =
  [ ("sort is idempotent", property (\xs -> sort (sort xs) == sort (xs :: [Int])))
  , ("sort keeps the length", property (\xs -> length (sort xs) == length (xs :: [Int])))
  , ("sort output is ordered", property (\xs -> let s = sort (xs :: [Int]) in and (zipWith (<=) s (drop 1 s))))
  , ("reverse twice is the identity", property (\xs -> reverse (reverse xs) == (xs :: [Int])))
  , ("queue behaves like a list", property (prop_model goodQueue))
  , ( "RLE roundtrips on runny strings"
    , forAll genRuns $ \s ->
        cover 70 (length s >= 4) "non-trivial" $
          decode (encode s) == s
    )
  , ("RLE never has two equal neighbours", forAll genRuns (\s -> let cs = map fst (encode s) in and (zipWith (/=) cs (drop 1 cs))))
  , ( "splitBill: sum, size and fairness"
    , forAll (choose (1, 12)) $ \people ->
        forAll (choose (0, 100000)) $ \cents ->
          let shares = splitBill people cents
           in sum shares == cents && length shares == people && maximum shares - minimum shares <= 1
    )
  ]
