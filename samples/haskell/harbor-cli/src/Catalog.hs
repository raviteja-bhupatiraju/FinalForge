-- | The domain: Harbor Foods products and what the tool does with them.  No command-line knowledge here.
module Catalog
  ( Category (..)
  , Product (..)
  , catalog
  , SortBy (..)
  , listProducts
  , priceFor
  , formatCents
  ) where

import Data.Char (toLower)
import Data.List (sortOn)

data Category = Fish | Bread | Soup
  deriving (Show, Eq, Enum, Bounded)

data Product = Product
  { sku :: String
  , title :: String
  , category :: Category
  , cents :: Int
  }
  deriving (Show, Eq)

catalog :: [Product]
catalog =
  [ Product "TR-01" "Smoked trout" Fish 1850
  , Product "SH-02" "Shrimp, 1 kg" Fish 2400
  , Product "RY-01" "Rye bread" Bread 650
  , Product "SD-03" "Sourdough loaf" Bread 720
  , Product "CH-07" "Chowder tub" Soup 900
  , Product "MI-02" "Miso soup, 4 pack" Soup 1100
  ]

data SortBy = ByName | ByPrice
  deriving (Show, Eq)

listProducts :: Maybe Category -> SortBy -> [Product]
listProducts cat order = sortKey (filter keep catalog)
  where
    keep p = maybe True (== category p) cat
    sortKey = case order of
      ByName -> sortOn (map toLower . title)
      ByPrice -> sortOn cents

-- | Price of @qty@ units with a percentage discount, in cents; 'Nothing' for an unknown SKU.
priceFor :: String -> Int -> Int -> Maybe Int
priceFor code qty discount = case [p | p <- catalog, map toLower (sku p) == map toLower code] of
  (p : _) -> Just (cents p * qty * (100 - discount) `div` 100)
  [] -> Nothing

formatCents :: Int -> String
formatCents c = "$" ++ show (c `div` 100) ++ "." ++ (if c `mod` 100 < 10 then "0" else "") ++ show (c `mod` 100)
