module Main (main) where

import qualified Data.Map as M
import Interp
import Test.Hspec

variables :: Store -> [(String, Int)]
variables = M.toList . vars

main :: IO ()
main = hspec $ do
  describe "the interpreter" $ do
    it "runs a loop and prints the total" $ do
      let ((r, st), out) = runKeepAll defaultConfig countdown
      r `shouldBe` Right ()
      out `shouldBe` ["print 15"]
      variables st `shouldBe` [("n", 0), ("total", 15)]
    it "traces assignments when the Config asks for it" $ do
      let (_, out) = runKeepAll defaultConfig {tracing = True} [Assign "a" (Lit 1)]
      out `shouldBe` ["  trace: a := 1"]
    it "reports unbound variables" $
      fst (fst (runKeepAll defaultConfig [Print (Var "ghost")])) `shouldBe` Left (Unbound "ghost")
    it "chooses a branch" $ do
      let (_, out) = runKeepAll defaultConfig [If (Lit 0) [Print (Lit 1)] [Print (Lit 2)]]
      out `shouldBe` ["print 2"]
    it "stops at the step limit" $
      fst (fst (runKeepAll defaultConfig {stepLimit = 20} forever)) `shouldBe` Left (StepLimit 20)
  describe "the order of the stack decides what an error keeps" $ do
    it "Writer at the bottom keeps the log, loses the state" $ do
      let (r, out) = runKeepLog defaultConfig broken
      r `shouldBe` Left DivideByZero
      out `shouldBe` ["print 12"]
    it "Except above State keeps both" $ do
      let ((r, st), out) = runKeepAll defaultConfig broken
      r `shouldBe` Left DivideByZero
      out `shouldBe` ["print 12"]
      variables st `shouldBe` [("crates", 12)]
    it "Either at the bottom keeps nothing" $
      runKeepNothing defaultConfig broken `shouldBe` Left DivideByZero
    it "all three agree when nothing goes wrong" $ do
      let ((_, s1), o1) = runKeepAll defaultConfig countdown
      fmap (\(((), s), o) -> (s, o)) (runKeepNothing defaultConfig countdown) `shouldBe` Right (s1, o1)
      let (r3, o3) = runKeepLog defaultConfig countdown
      fmap (\((), s) -> (s, o3)) r3 `shouldBe` Right (s1, o1)
