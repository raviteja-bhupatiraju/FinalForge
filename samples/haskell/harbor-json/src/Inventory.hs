{-# LANGUAGE DeriveGeneric #-}
{-# LANGUAGE OverloadedStrings #-}

-- | The data of an inventory file, and how it maps to and from JSON.
--
-- With aeson a record type and its JSON shape are linked by two classes, 'FromJSON' (reading)
-- and 'ToJSON' (writing).  You can DERIVE them from the record with generics (see 'Inventory'),
-- or WRITE them (see 'Item') when the JSON should look different from the Haskell: other field
-- names, defaults, validation.
module Inventory
  ( Category (..)
  , Item (..)
  , Inventory (..)
  , decodeInventory
  ) where

import Data.Aeson
import qualified Data.ByteString.Lazy as BL
import Data.Char (toLower)
import qualified Data.Text as T
import GHC.Generics (Generic)

data Category = Fish | Bread | Soup | Other
  deriving (Show, Eq, Ord, Enum, Bounded)

-- | In JSON a category is a lower-case word; anything unknown is an error that names the allowed words.
instance FromJSON Category where
  parseJSON = withText "Category" $ \t -> case [c | c <- [minBound .. maxBound], T.unpack t == map toLower (show c)] of
    [c] -> pure c
    _ -> fail ("unknown category " ++ show t ++ ", expected one of fish, bread, soup, other")

instance ToJSON Category where
  toJSON = toJSON . map toLower . show

data Item = Item
  { sku :: String
  , name :: String
  , category :: Category
  , unitPrice :: Double
  , quantity :: Int
  , tags :: [String]
  }
  deriving (Show, Eq)

-- | Written by hand: JSON uses snake_case (@unit_price@), the tags may be missing (then @[]@), and
-- a negative quantity is rejected while reading.
instance FromJSON Item where
  parseJSON = withObject "Item" $ \o -> do
    q <- o .: "quantity"
    if q < 0 then fail "quantity cannot be negative" else pure ()
    Item
      <$> o .: "sku"
      <*> o .: "name"
      <*> o .: "category"
      <*> o .: "unit_price"
      <*> pure q
      <*> o .:? "tags" .!= []

instance ToJSON Item where
  toJSON i =
    object
      [ "sku" .= sku i
      , "name" .= name i
      , "category" .= category i
      , "unit_price" .= unitPrice i
      , "quantity" .= quantity i
      , "tags" .= tags i
      ]

-- | A depot's inventory.  These instances are DERIVED: the field @invDepot@ becomes the key @depot@
-- (drop the prefix, then camelCase to snake_case).
data Inventory = Inventory
  { invDepot :: String
  , invUpdated :: String
  , invItems :: [Item]
  }
  deriving (Show, Eq, Generic)

jsonOptions :: Options
jsonOptions = defaultOptions {fieldLabelModifier = camelTo2 '_' . drop 3}

instance FromJSON Inventory where
  parseJSON = genericParseJSON jsonOptions

instance ToJSON Inventory where
  toJSON = genericToJSON jsonOptions

-- | Decode a whole document.  The 'Left' message says WHERE it went wrong, for example
-- @Error in $.items[2].quantity: ...@.
decodeInventory :: BL.ByteString -> Either String Inventory
decodeInventory = eitherDecode
