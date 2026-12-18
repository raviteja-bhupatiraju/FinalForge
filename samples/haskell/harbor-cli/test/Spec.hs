module Main (main) where

import Catalog
import Cli
import Data.List (isInfixOf)
import Test.Hspec

isLeft :: Either a b -> Bool
isLeft = either (const True) (const False)

leftText :: Either String a -> String
leftText = either id (const "")

main :: IO ()
main = hspec $ do
  describe "parsing arguments (a pure function)" $ do
    it "no arguments means list" $ parseArgs [] `shouldBe` Right (List Nothing ByName)
    it "list with options" $
      parseArgs ["list", "--category", "soup", "-s", "price"] `shouldBe` Right (List (Just Soup) ByPrice)
    it "categories are case insensitive" $ parseArgs ["list", "-c", "FISH"] `shouldBe` Right (List (Just Fish) ByName)
    it "price with defaults" $ parseArgs ["price", "TR-01"] `shouldBe` Right (Price "TR-01" 1 0)
    it "price with everything" $ parseArgs ["price", "RY-01", "-n", "4", "--discount", "25"] `shouldBe` Right (Price "RY-01" 4 25)
    it "categories" $ parseArgs ["categories"] `shouldBe` Right Categories
  describe "validation" $ do
    it "rejects a zero quantity with our message" $ do
      leftText (parseArgs ["price", "TR-01", "--qty", "0"]) `shouldSatisfy` ("at least 1" `isInfixOf`)
    it "rejects a discount above 100" $ parseArgs ["price", "TR-01", "-d", "101"] `shouldSatisfy` isLeft
    it "rejects an unknown category" $ parseArgs ["list", "-c", "dessert"] `shouldSatisfy` isLeft
    it "rejects an unknown command" $ parseArgs ["frobnicate"] `shouldSatisfy` isLeft
    it "requires the SKU" $ parseArgs ["price"] `shouldSatisfy` isLeft
    it "generates help" $ do
      let msg = leftText (parseArgs ["--help"])
      msg `shouldSatisfy` ("harbor-cli - a small catalog tool" `isInfixOf`)
      msg `shouldSatisfy` ("price" `isInfixOf`)
  describe "running commands" $ do
    it "lists by price" $ map (take 5) (run (List (Just Bread) ByPrice)) `shouldBe` ["RY-01", "SD-03"]
    it "prices with a discount" $ run (Price "RY-01" 2 50) `shouldBe` ["2 x RY-01 at 50% off: $6.50"]
    it "knows when a product is unknown" $ run (Price "ZZ-00" 1 0) `shouldBe` ["unknown product ZZ-00"]
    it "sku lookup ignores case" $ priceFor "tr-01" 1 0 `shouldBe` Just 1850
    it "formats cents" $ (formatCents 705, formatCents 1850) `shouldBe` ("$7.05", "$18.50")
