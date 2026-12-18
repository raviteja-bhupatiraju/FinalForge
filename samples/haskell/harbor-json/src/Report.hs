{-# LANGUAGE DeriveGeneric #-}

-- | Turning an inventory into a report, which is itself JSON-able.
module Report (Report (..), report, lowStockLimit) where

import Data.Aeson
import Data.List (sortOn)
import qualified Data.Map.Strict as Map
import GHC.Generics (Generic)
import Inventory

data Report = Report
  { rpDepot :: String
  , rpItemCount :: Int
  , rpTotalValue :: Double
  , rpValueByCategory :: Map.Map String Double
  , rpLowStock :: [String]
  }
  deriving (Show, Eq, Generic)

instance ToJSON Report where
  toJSON = genericToJSON defaultOptions {fieldLabelModifier = camelTo2 '_' . drop 2}

-- | Items with fewer units than this need reordering.
lowStockLimit :: Int
lowStockLimit = 10

money :: Double -> Double
money x = fromIntegral (round (x * 100) :: Integer) / 100

report :: Inventory -> Report
report inv =
  Report
    { rpDepot = invDepot inv
    , rpItemCount = length items
    , rpTotalValue = money (sum (map value items))
    , rpValueByCategory = Map.map money (Map.fromListWith (+) [(show (category i), value i) | i <- items])
    , rpLowStock = map name (sortOn quantity [i | i <- items, quantity i < lowStockLimit])
    }
  where
    items = invItems inv
    value i = unitPrice i * fromIntegral (quantity i)
