module Main (main) where

import Props
import qualified Queue
import Rle
import Split
import Test.QuickCheck
import Test.Tasty
import Test.Tasty.HUnit
import Test.Tasty.QuickCheck (testProperty)

main :: IO ()
main =
  defaultMain $
    testGroup
      "quickcheck-lab"
      [ testGroup "properties" [testProperty name prop | (name, prop) <- propertyList]
      , testGroup
          "the planted bug"
          [ testProperty "the model test catches the bad queue" (expectFailure (property (prop_model badQueue)))
          , testCase "the smallest failing input is short" $ do
              r <- quickCheckWithResult stdArgs {chatty = False, maxSuccess = 1000} (property (prop_model badQueue))
              case r of
                Failure {failingTestCase = shown} -> assertBool ("small: " ++ concat shown) (all ((< 60) . length) shown)
                _ -> assertFailure "expected a failure"
          ]
      , testGroup
          "examples (still useful next to properties)"
          [ testCase "queue is first-in first-out" $ do
              let q = Queue.push 3 (Queue.push 2 (Queue.push 1 Queue.empty))
              Queue.toList q @?= [1, 2, 3]
              fmap fst (Queue.pop q) @?= Just 1
          , testCase "rle" $ encode "aaabcc" @?= [('a', 3), ('b', 1), ('c', 2)]
          , testCase "split a bill" $ splitBill 3 100 @?= [34, 33, 33]
          ]
      ]
