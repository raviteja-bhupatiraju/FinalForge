module Main (main) where

import Data.Aeson (decode, eitherDecode, encode)
import qualified Data.ByteString.Lazy.Char8 as BC
import Data.List (isInfixOf)
import qualified Data.Map.Strict as Map
import Inventory
import Report
import SampleData
import Test.Hspec

parsed :: Inventory
parsed = either error id (decodeInventory (BC.pack goodInventory))

main :: IO ()
main = hspec $ do
  describe "decoding" $ do
    it "reads a whole inventory" $ do
      invDepot parsed `shouldBe` "Bayside"
      length (invItems parsed) `shouldBe` 5
    it "maps snake_case keys" $ unitPrice (head (invItems parsed)) `shouldBe` 18.5
    it "defaults missing tags to the empty list" $ tags (invItems parsed !! 1) `shouldBe` []
    it "reads tags when present" $ tags (head (invItems parsed)) `shouldBe` ["smoked", "local"]
    it "reads categories" $ map category (invItems parsed) `shouldBe` [Fish, Fish, Bread, Soup, Other]
  describe "errors point at the problem" $ do
    it "unknown category" $
      decodeInventory (BC.pack badCategory) `shouldSatisfy` either (\e -> "items[1].category" `isInfixOf` e && "dessert" `isInfixOf` e) (const False)
    it "wrong type" $
      decodeInventory (BC.pack badPrice) `shouldSatisfy` either ("unit_price" `isInfixOf`) (const False)
    it "negative quantity" $
      decodeInventory (BC.pack negativeQuantity) `shouldSatisfy` either ("negative" `isInfixOf`) (const False)
    it "not JSON at all" $
      decodeInventory (BC.pack notJson) `shouldSatisfy` either (const True) (const False)
  describe "encoding" $ do
    it "round trips" $ decode (encode parsed) `shouldBe` Just parsed
    it "writes snake_case" $ BC.unpack (encode (head (invItems parsed))) `shouldSatisfy` ("unit_price" `isInfixOf`)
    it "a category is a lower-case word" $ encode Soup `shouldBe` BC.pack "\"soup\""
    it "a bad category does not decode" $ (eitherDecode (BC.pack "\"dessert\"") :: Either String Category) `shouldSatisfy` either (const True) (const False)
  describe "report" $ do
    let r = report parsed
    it "counts items" $ rpItemCount r `shouldBe` 5
    it "totals the value" $ rpTotalValue r `shouldBe` 740 + 144 + 780 + 72 + 650
    it "groups by category" $ Map.toList (rpValueByCategory r) `shouldBe` [("Bread", 780), ("Fish", 884), ("Other", 650), ("Soup", 72)]
    it "finds low stock, lowest first" $ rpLowStock r `shouldBe` ["Shrimp, 1 kg", "Chowder tub"]
