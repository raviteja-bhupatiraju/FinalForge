module Main (main) where

import Control.Concurrent.Async (concurrently, race)
import Control.Concurrent (threadDelay)
import Test.Hspec
import Work

main :: IO ()
main = hspec $ do
  describe "pure functions" $ do
    it "counts primes" $ countPrimesTo 100 `shouldBe` 25
    it "knows Collatz lengths" $ collatzLength 27 `shouldBe` 112
  describe "parallel versions give the same answers" $ do
    it "longest Collatz chain" $ longestCollatzPar 30000 `shouldBe` longestCollatz 30000
    it "primes per block" $ primesPerBlockPar 8 500 1 `shouldBe` primesPerBlock 8 500 1
    it "word lengths" $ wordLengthsPar (words "to be or not to be") `shouldBe` [2, 2, 2, 3, 2, 2]
    it "no blocks" $ primesPerBlockPar 0 500 1 `shouldBe` []
  describe "async" $ do
    it "concurrently returns both results in order" $
      concurrently (threadDelay 1000 >> pure 'a') (pure 'b') `shouldReturn` ('a', 'b')
    it "race gives the faster side" $
      race (threadDelay 200000 >> pure (1 :: Int)) (pure 'x') `shouldReturn` Right 'x'
