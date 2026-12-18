module Main (main) where

import Shop
import Test.Tasty
import Test.Tasty.HUnit

main :: IO ()
main =
  defaultMain $
    testGroup
      "free-shop"
      [ testGroup
          "pure interpreter"
          [ testCase "unknown products are reported" $ do
              let (r, out, bal) = runPure catalog 1000 (buy "caviar" 1)
              r @?= Nothing
              out @?= ["we do not sell caviar"]
              bal @?= 1000
          , testCase "a purchase reduces the balance" $ do
              let (r, _, bal) = runPure catalog 5000 (buy "rye" 2)
              r @?= Just 1300
              bal @?= 3700
          , testCase "too little money is declined" $ do
              let (r, out, bal) = runPure catalog 100 (buy "trout" 1)
              r @?= Nothing
              out @?= ["payment for trout was declined"]
              bal @?= 100
          , testCase "the whole basket" $ do
              let (spent, _, left) = runPure catalog 10000 basket
              spent @?= 2 * 1850 + 3 * 650 + 2400
              left @?= 10000 - spent
          , testCase "monad law: pure a >>= f is f a" $ do
              let f n = buy "rye" n
              runPure catalog 5000 (pure 2 >>= f) @?= runPure catalog 5000 (f 2)
          ]
      , testGroup
          "dry run"
          [ testCase "counts instructions" $ instructions (say "a" >> say "b") @?= 2
          , testCase "a buy is lookup, charge and say" $ instructions (buy "rye" 1) @?= 3
          ]
      , testCase "IO interpreter agrees with the pure one" $ do
          r <- runIO catalog 5000 (buy "shrimp" 2)
          let (p, _, _) = runPure catalog 5000 (buy "shrimp" 2)
          r @?= p
      ]
