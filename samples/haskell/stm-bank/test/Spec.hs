module Main (main) where

import Bank
import Control.Concurrent (forkIO, threadDelay)
import Control.Concurrent.Async (mapConcurrently_)
import Control.Concurrent.STM
import Control.Monad (replicateM_)
import Philosophers
import System.Timeout (timeout)
import Test.Hspec

main :: IO ()
main = hspec $ do
  describe "Bank" $ do
    it "transfers money" $ do
      a <- newAccount 100
      b <- newAccount 0
      atomically (transfer a b 40)
      (,) <$> atomically (balance a) <*> atomically (balance b) `shouldReturn` (60, 40)
    it "tryTransfer refuses instead of blocking" $ do
      a <- newAccount 10
      b <- newAccount 0
      ok <- atomically (tryTransfer a b 11)
      ok `shouldBe` False
      atomically (balance a) `shouldReturn` 10
    it "transferEither explains" $ do
      a <- newAccount 10
      b <- newAccount 0
      atomically (transferEither a b 0) `shouldReturn` Left "amount must be positive"
      atomically (transferEither a b 99) `shouldReturn` Left "insufficient funds"
      atomically (transferEither a b 3) `shouldReturn` Right ()
    it "keeps the total constant under heavy contention" $ do
      accs <- mapM newAccount (replicate 4 500)
      let hammer k = replicateM_ 500 $ do
            let from = accs !! (k `mod` 4)
                to = accs !! ((k + 1) `mod` 4)
            _ <- atomically (tryTransfer from to 7)
            atomically (tryTransfer to from 3)
      mapConcurrently_ hammer [0 .. 7]
      atomically (total accs) `shouldReturn` 2000
    it "retry blocks until money arrives" $ do
      a <- newAccount 0
      b <- newAccount 0
      done <- newEmptyTMVarIO
      _ <- forkIO (atomically (transfer a b 50) >> atomically (putTMVar done ()))
      threadDelay 20000
      atomically (isEmptyTMVar done) `shouldReturn` True
      atomically (deposit a 50)
      timeout 2000000 (atomically (takeTMVar done)) `shouldReturn` Just ()
      atomically (balance b) `shouldReturn` 50
  describe "Philosophers" $
    it "everyone eats and the table does not deadlock" $
      timeout 20000000 (dine 5 20) `shouldReturn` Just (replicate 5 20)
